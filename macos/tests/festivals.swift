import Foundation

/// The same days as `moving_days` in the Windows version.
@main struct FestivalChecks {
    static func main() {
        let calendar = Calendar(identifier: .gregorian)
        func name(_ year: Int, _ month: Int, _ day: Int) -> String {
            Festival.on(calendar.date(from: DateComponents(year: year, month: month, day: day, hour: 12))!, allFull: false)?.name ?? ""
        }
        let names = ["母亲节", "父亲节", "感恩节", "冬至", "复活节", "排灯节"]
        for (year, dates) in [
            (2026, [(5, 10), (6, 21), (11, 26), (12, 22), (4, 5), (11, 8)]),
            (2027, [(5, 9), (6, 20), (11, 25), (12, 22), (3, 28), (10, 29)]),
            (2028, [(5, 14), (6, 18), (11, 23), (12, 21), (4, 16), (10, 17)]),
            (2029, [(5, 13), (6, 17), (11, 22), (12, 21), (4, 1), (11, 5)]),
            (2032, [(5, 9), (6, 20), (11, 25), (12, 21), (3, 28), (11, 2)]),
        ] {
            for ((month, day), wanted) in zip(dates, names) {
                precondition(name(year, month, day) == wanted, "\(year)-\(month)-\(day)")
            }
            var found = 0
            for offset in 0..<365 {
                let date = calendar.date(from: DateComponents(year: year, month: 1, day: 1 + offset, hour: 12))!
                if let today = Festival.on(date, allFull: false), names.contains(today.name) { found += 1 }
            }
            precondition(found == names.count, "\(year): \(found)")
        }
        for (month, day, wanted) in [(3, 17, "圣帕特里克节"), (4, 13, "泼水节"), (11, 2, "亡灵节"), (2, 14, "情人节"), (12, 25, "圣诞"), (3, 2, "")] {
            precondition(name(2027, month, day) == wanted)
        }
        precondition(name(2036, 10, 18) == "")
        print("Festival dates checked")
    }
}
