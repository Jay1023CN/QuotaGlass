import AppKit
let a = CommandLine.arguments
func key(_ code: CGKeyCode) { for d in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: d)!.post(tap: .cghidEventTap); usleep(40000) } }
if a[1] == "keys" { for c in a.dropFirst(2) { key(CGKeyCode(c)!) } }
if a[1] == "windows" {
    print("--", a.dropFirst(2).joined(separator: " "))
    for w in CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[CFString: Any]] {
        let b = CGRect(dictionaryRepresentation: w[kCGWindowBounds] as! CFDictionary)!
        print(w[kCGWindowOwnerName] ?? "", w[kCGWindowLayer] ?? "", "a", w[kCGWindowAlpha] ?? "", Int(b.minX), Int(b.minY), Int(b.width), Int(b.height))
    }
}
