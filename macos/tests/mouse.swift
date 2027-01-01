// Plays the pointer for macos/tests/look.sh: mouse <click|alt-click|right|drag|hold|scroll> x y [x2 y2]. `hold` ends without letting go.
// `mouse screen 0 0` gives the screen its smallest usable size and `mouse screen 1 0` its largest.
import AppKit

let arguments = CommandLine.arguments
let numbers = arguments.dropFirst(2).compactMap(Double.init)
let from = CGPoint(x: numbers[0], y: numbers[1])

if arguments[1] == "screen" {
    let modes = (CGDisplayCopyAllDisplayModes(CGMainDisplayID(), nil) as? [CGDisplayMode] ?? [])
        .filter { $0.width >= 1024 && $0.isUsableForDesktopGUI() }.sorted { $0.width * $0.height < $1.width * $1.height }
    print(modes.map { "\($0.width)x\($0.height)" })
    var change: CGDisplayConfigRef?
    if let mode = numbers[0] == 0 ? modes.first : modes.last, CGBeginDisplayConfiguration(&change) == .success {
        CGConfigureDisplayWithDisplayMode(change, CGMainDisplayID(), mode, nil)
        // The screen would change back as soon as this program ends.
        print(CGCompleteDisplayConfiguration(change, .forSession) == .success)
    }
    sleep(2)
    exit(0)
}

func post(_ type: CGEventType, _ point: CGPoint, _ flags: CGEventFlags = []) {
    let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)!
    event.flags = flags
    event.post(tap: .cghidEventTap)
    usleep(9000)
}

if arguments[1] == "glide" {
    let start = CGEvent(source: nil)!.location, began = CACurrentMediaTime()
    while CACurrentMediaTime() - began < 0.45 {
        let share = (CACurrentMediaTime() - began) / 0.45, eased = share * share * (3 - 2 * share)
        post(.mouseMoved, CGPoint(x: start.x + (from.x - start.x) * eased, y: start.y + (from.y - start.y) * eased))
    }
    post(.mouseMoved, from)
    exit(0)
}
if arguments[1] == "key" {
    for isDown in [true, false] {
        CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(numbers[0]), keyDown: isDown)!.post(tap: .cghidEventTap)
        usleep(30000)
    }
    exit(0)
}
post(.mouseMoved, from)
usleep(80000)
switch arguments[1] {
case "move": break
case "down": post(.leftMouseDown, from)
case "up": post(.leftMouseUp, from)
case "right":
    CGEvent(mouseEventSource: nil, mouseType: .rightMouseDown, mouseCursorPosition: from, mouseButton: .right)!.post(tap: .cghidEventTap)
    CGEvent(mouseEventSource: nil, mouseType: .rightMouseUp, mouseCursorPosition: from, mouseButton: .right)!.post(tap: .cghidEventTap)
case "shake":
    post(.leftMouseDown, from)
    let start = CACurrentMediaTime()
    while CACurrentMediaTime() - start < 1.5 {
        post(.leftMouseDragged, CGPoint(x: from.x + 60 * sin((CACurrentMediaTime() - start) / 0.5 * 2 * .pi), y: from.y))
    }
    post(.leftMouseDragged, from)
    post(.leftMouseUp, from)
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
