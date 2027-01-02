import Foundation

/// Compare the original three-part versions numerically, while requiring a real
/// calendar date for every public date-based release. Older releases stay valid.
struct ReleaseVersion: Comparable {
    let parts: [UInt32]

    init?(_ text: String) {
        let raw = text.split(separator: ".", omittingEmptySubsequences: false)
        guard raw.count == 3, raw.allSatisfy({ !$0.isEmpty && $0.utf8.allSatisfy { (48...57).contains($0) } }) else { return nil }
        let values = raw.compactMap { UInt32($0) }
        guard values.count == 3 else { return nil }
        if values[0] >= 2026 {
            guard raw[0].count == 4, raw[1].count == 4, values[2] > 0,
                  String(values[2]) == raw[2] else { return nil }
            let year = Int(values[0]), month = Int(values[1] / 100), day = Int(values[1] % 100)
            let leap = year.isMultiple(of: 400) || (year.isMultiple(of: 4) && !year.isMultiple(of: 100))
            let days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
            guard (1...12).contains(month), (1...days[month - 1]).contains(day) else { return nil }
        } else if raw.enumerated().contains(where: { String(values[$0.offset]) != $0.element }) {
            return nil
        }
        parts = values
    }

    static func < (lhs: ReleaseVersion, rhs: ReleaseVersion) -> Bool {
        lhs.parts.lexicographicallyPrecedes(rhs.parts)
    }
}

/// A conservative reader for GitHub's public releases and expanded-assets pages.
/// Public pages omit drafts; explicitly labelled pre-releases/drafts are never candidates.
enum ReleasePages {
    private static func matches(_ pattern: String, _ value: String) -> [[String]] {
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return [] }
        let ns = value as NSString
        return regex.matches(in: value, range: NSRange(location: 0, length: ns.length)).map { match in
            (0..<match.numberOfRanges).map { i in
                let r = match.range(at: i)
                return r.location == NSNotFound ? "" : ns.substring(with: r)
            }
        }
    }

    static func tags(_ html: String, repository: String) -> [String] {
        let sections = matches(#"(?s)<section\b[^>]*\bid="release-(v[0-9]+\.[0-9]+\.[0-9]+)"[^>]*>(.*?)</section>"#, html)
        return Array(Set(sections.compactMap { part -> String? in
            guard ReleaseVersion(String(part[1].dropFirst())) != nil,
                  part[2].contains("href=\"/\(repository)/releases/tag/\(part[1])\""),
                  matches(#"(?i)>\s*(?:Pre-release|Draft)\s*<"#, part[2]).isEmpty else { return nil }
            return part[1]
        })).sorted {
            guard let left = ReleaseVersion(String($0.dropFirst())), let right = ReleaseVersion(String($1.dropFirst())) else { return false }
            return left > right
        }
    }

    /// Locate the exact download URL and SHA in the same list item. Missing assets
    /// are a normal platform mismatch; a matching asset with no unique digest is invalid.
    enum Digest: Equatable { case missing, invalid, found(String) }
    static func digest(_ html: String, repository: String, tag: String, asset: String) -> Digest {
        let href = "href=\"/\(repository)/releases/download/\(tag)/\(asset)\""
        let rows = matches(#"(?s)<li\b[^>]*>(.*?)</li>"#, html).filter { $0[1].contains(href) }
        if rows.isEmpty {
            let download = "href=\"/\(repository)/releases/download/\(tag)/"
            let archive = "href=\"/\(repository)/archive/refs/tags/\(tag)."
            let validListing = html.contains("<li") && html.contains("</li>") &&
                (html.contains(download) || html.contains(archive))
            return html.contains(href) || !validListing ? .invalid : .missing
        }
        guard rows.count == 1 else { return .invalid }
        let values = Set(matches(#">sha256:([0-9a-fA-F]{64})<"#, rows[0][1]).map { "sha256:" + $0[1].lowercased() })
        guard values.count == 1, let digest = values.first else { return .invalid }
        return .found(digest)
    }
}


/// The GitHub release contract. Update checking and displayed notes use the same
/// strict tag/version filters; a different platform's latest release is not this Mac's.
struct ReleaseMetadata: Decodable {
    struct Asset: Decodable {
        let name: String
        let digest: String?
        var size: Int?
    }
    let tag_name: String
    let assets: [Asset]
    let draft: Bool
    let prerelease: Bool
    let body: String?
    var version: String { tag_name.hasPrefix("v") ? String(tag_name.dropFirst()) : "" }
    var parsedVersion: ReleaseVersion? { ReleaseVersion(version) }

    func verifiedAsset(named name: String) -> Asset? {
        let matching = assets.filter { $0.name == name }
        guard matching.count == 1, let asset = matching.first, let digest = asset.digest,
              digest.range(of: #"^sha256:[a-fA-F0-9]{64}$"#, options: .regularExpression) != nil
        else { return nil }
        return asset
    }

    static func newest(in releases: [Self], after installed: ReleaseVersion, asset: String, refused: String? = nil) -> Self? {
        releases.compactMap { release -> (ReleaseVersion, Self)? in
            guard !release.draft, !release.prerelease, release.verifiedAsset(named: asset) != nil,
                  let parsed = release.parsedVersion, parsed > installed, release.version != refused else { return nil }
            return (parsed, release)
        }.max { $0.0 < $1.0 }?.1
    }

    /// The current release's exact heading from the bundled changelog. This
    /// keeps the installed version's notes available offline, like the Windows
    /// letter, without accidentally reading a later Windows-only release.
    static func notes(in markdown: String, for installed: String) -> String? {
        guard ReleaseVersion(installed) != nil else { return nil }
        var found = false, lines: [String] = []
        for line in markdown.components(separatedBy: .newlines) {
            if line.hasPrefix("## ") {
                if found { break }
                let heading = line.dropFirst(3)
                if heading.hasPrefix(installed) {
                    let tail = heading.dropFirst(installed.count)
                    found = tail.isEmpty || tail.first.map { $0.isWhitespace || $0 == "（" || $0 == "(" } == true
                }
            } else if found { lines.append(line) }
        }
        let body = lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        return found && !body.isEmpty ? body : nil
    }

    /// A UI confirmation names one exact release. The CLI and unattended
    /// checks deliberately have no expected tag and retain their original behavior.
    static func matchesExpected(_ candidate: String?, _ expected: String?) -> Bool {
        expected == nil || candidate == expected
    }

    func notes(for installed: String) -> String? {
        guard ReleaseVersion(installed) != nil, tag_name == "v" + installed,
              !draft, !prerelease, let body, !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else { return nil }
        return body
    }
}


/// Preserve the release's actual wording, but separate an explicitly marked
/// title from regular body text. No fabricated headings or remote rendering.
struct ReleaseLetterItem: Equatable {
    var title: String?
    var body: String

    static func parse(_ markdown: String) -> [Self] {
        var items: [Self] = []
        func plain(_ string: String) -> String {
            string.replacingOccurrences(of: "**", with: "").replacingOccurrences(of: "`", with: "")
        }
        for raw in markdown.components(separatedBy: .newlines) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty else { continue }
            if line.hasPrefix("# ") || line.hasPrefix("## ") || line.hasPrefix("### ") {
                let title = String(line.drop(while: { $0 == "#" || $0 == " " }))
                items.append(Self(title: plain(title), body: ""))
            } else if line.hasPrefix("- ") || line.hasPrefix("* ") {
                let value = String(line.dropFirst(2))
                if value.hasPrefix("**"), let end = value.dropFirst(2).range(of: "**") {
                    let head = String(value[value.index(value.startIndex, offsetBy: 2)..<end.lowerBound])
                    let tail = String(value[end.upperBound...]).drop(while: { ":：,，。；;".contains($0) || $0.isWhitespace })
                    items.append(Self(title: plain(head), body: plain(String(tail))))
                } else { items.append(Self(title: nil, body: plain(value))) }
            } else if let last = items.indices.last {
                if items[last].body.isEmpty { items[last].body = plain(line) }
                else { items[last].body += "\n" + plain(line) }
            } else { items.append(Self(title: nil, body: plain(line))) }
        }
        return items
    }

    /// The same without the year.
    static func dayLabel(_ version: String) -> String? {
        dateLabel(version).flatMap { $0.components(separatedBy: "年").last }
    }

    /// Calendar versions encode the Beijing publication day, not an invented time.
    static func dateLabel(_ version: String) -> String? {
        guard let parsed = ReleaseVersion(version), parsed.parts[0] >= 2026 else { return nil }
        let month = parsed.parts[1] / 100, day = parsed.parts[1] % 100
        return "\(parsed.parts[0])年\(month)月\(day)日"
    }
}
