// Plays the pointer for macos/tests/look.sh: mouse <click|alt-click|right|drag|hold|scroll> x y [x2 y2]. `hold` ends without letting go.
import AppKit

let arguments = CommandLine.arguments
let numbers = arguments.dropFirst(2).compactMap(Double.init)
let from = CGPoint(x: numbers[0], y: numbers[1])

func post(_ type: CGEventType, _ point: CGPoint, _ flags: CGEventFlags = []) {
    let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)!
    event.flags = flags
    event.post(tap: .cghidEventTap)
    usleep(9000)
}

post(.mouseMoved, from)
usleep(80000)
switch arguments[1] {
case "move": break
case "up": post(.leftMouseUp, from)
case "right":
    CGEvent(mouseEventSource: nil, mouseType: .rightMouseDown, mouseCursorPosition: from, mouseButton: .right)!.post(tap: .cghidEventTap)
    CGEvent(mouseEventSource: nil, mouseType: .rightMouseUp, mouseCursorPosition: from, mouseButton: .right)!.post(tap: .cghidEventTap)
case "drag", "hold":
    let to = CGPoint(x: numbers[2], y: numbers[3])
    post(.leftMouseDown, from)
    for step in 1...50 {
        let share = Double(step) / 50
        post(.leftMouseDragged, CGPoint(x: from.x + (to.x - from.x) * share, y: from.y + (to.y - from.y) * share))
    }
    if arguments[1] == "drag" { post(.leftMouseUp, to) }
default:
    let flags: CGEventFlags = arguments[1] == "alt-click" ? .maskAlternate : []
    post(.leftMouseDown, from, flags)
    post(.leftMouseUp, from, flags)
}
