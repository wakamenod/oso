// oso's drawing program for the iPhone and the iPad (ADR 0360, steps 7 and 8b3). oso compiles it, puts it in the place of the app's own program
// in a copy of the built app, and starts it once for each picture in a simulator of its own, which shows no window. It
// loads the app's code, draws one preview to a PNG and ends.
//
//     draw LIBRARY FUNCTION PICTURE SCALE WHOLE DARK DARK_WHOLE [-OsoFirst FRAMEWORK]… -AppleLanguages (LANGUAGE)
//         [-OsoOrientation landscape|portrait] -OsoSaid FILE
//
// They are as in the Mac's program, `draw.swift`, but: the LIBRARY is the one of its name beside this program, the SCALE is
// the device's own, the page is the device's screen, and FILE gets the errors, as `simctl` gives back neither all of them
// nor how it ended. The orientation is given on an iPad alone.
import MachO
import SwiftUI
import UIKit

/// How long a view has to fetch what it shows. There is no sign that says when one is ready.
let settling = 0.5
/// How long the pictures after the first have together, in seconds.
let others = 7.0
/// A view is at rest once this many looks in a row found what the one before them did, this far apart. A look that comes
/// `late` counts for none, as the system may have had no time to draw: so a busy Mac makes it wait, and not end early.
let looks = 5
let apart = 0.1
let late = 0.3
/// How many frames the screen has to have shown over those looks.
let frames = 6
/// How long a view is waited for that does not come to rest, in seconds.
let restless = 2.0
/// How long an iPad has to turn, in seconds.
let turning = 1.5
/// The largest file it writes, so that errors without end do not fill the disk.
let largest: rlim_t = 64 * 1024 * 1024

let words = CommandLine.arguments

func after(_ option: String) -> [String] {
    zip(words, words.dropFirst()).filter { $0.0 == option }.map(\.1)
}

func fail(_ why: String) -> Never {
    FileHandle.standardError.write(Data("\noso: \(why)\n".utf8))
    _exit(3)
}

/// Whether an iPad is to be in landscape, and `nil` on an iPhone.
let isWide = after("-OsoOrientation").last.map { $0 == "landscape" }

/// Lets SwiftUI and the system work.
@MainActor func turn(_ seconds: Double) {
    RunLoop.main.run(until: Date() + seconds)
}

/// Whether no other file was loaded for the framework at `path`: a picture of the old code would be no picture.
func isAlone(_ path: String) -> Bool {
    let parts = path.split(separator: "/")
    guard let framework = parts.last(where: { $0.hasSuffix(".framework") }), let name = parts.last else { return false }
    let loaded = (0..<_dyld_image_count()).filter {
        let parts = String(cString: _dyld_get_image_name($0)).split(separator: "/")
        return parts.last == name && parts.contains(framework)
    }
    return loaded.count == 1
}

@MainActor func made() -> AnyView {
    guard words.count >= 8, words[2].hasPrefix("oso_preview_") else { fail("it was started wrongly") }
    let first = after("-OsoFirst")
    for library in first where dlopen(library, RTLD_NOW) == nil { fail(String(cString: dlerror())) }
    // In the installed app, and not in oso's copy of it.
    let library = Bundle.main.bundleURL.appendingPathComponent((words[1] as NSString).lastPathComponent)
    guard let app = dlopen(library.path, RTLD_NOW) else { fail(String(cString: dlerror())) }
    for library in first where !isAlone(library) { fail("the build's own library was loaded too") }
    // oso knows these words.
    guard let function = dlsym(app, words[2]) else { fail("the app has no such preview") }
    typealias Make = @convention(c) (UnsafeMutableRawPointer) -> Void
    var given: AnyView?
    withUnsafeMutablePointer(to: &given) { unsafeBitCast(function, to: Make.self)(UnsafeMutableRawPointer($0)) }
    guard let given else { fail("the preview gave no view") }
    return given
}

/// Gives `window` the iPad's orientation that is wanted. If the system does not turn it, the window alone gets that
/// size: both of an iPad's size classes are regular either way, so the view is laid out as in one that was turned.
@MainActor func orient(_ window: UIWindow) {
    let isRight = { isWide == nil || (window.bounds.width > window.bounds.height) == isWide }
    if isRight() { return }
    let wanted: UIInterfaceOrientationMask = isWide == true ? .landscapeRight : .portrait
    window.windowScene?.requestGeometryUpdate(.iOS(interfaceOrientations: wanted)) { _ in }
    let end = Date() + turning
    while !isRight(), Date() < end { turn(apart) }
    if !isRight() {
        window.frame = CGRect(x: 0, y: 0, width: window.bounds.height, height: window.bounds.width)
    }
    turn(settling)
}

/// `view` as it is on the screen, in sRGB with 8 bits.
@MainActor func image(_ view: UIView) -> UIImage {
    let format = UIGraphicsImageRendererFormat(for: view.traitCollection)
    format.preferredRange = .standard
    return UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { _ in
        view.drawHierarchy(in: view.bounds, afterScreenUpdates: true)
    }
}

/// Counts the frames that the screen shows. On a busy Mac they come late, as all that the system draws.
@MainActor final class Frames: NSObject {
    static let shown = Frames()
    private(set) var count = 0
    private var link: CADisplayLink?

    func begin() {
        link = CADisplayLink(target: self, selector: #selector(one))
        link?.add(to: .main, forMode: .common)
    }

    @objc private func one() { count += 1 }
}

/// The picture of `view` once it is at rest, and whether it came to rest in time. One that did not gives its last.
///
/// There is no public sign that the system has drawn a view. The glass of a bar or a side list is the system's own
/// drawing: it comes, and turns dark, some time after the view is laid out, and no animation of the app's says when. So
/// what counts is that nothing changes for a while in which the system did draw.
@MainActor func rested(_ view: UIView) -> (Data?, Bool) {
    let pixels = { (image: UIImage) in image.cgImage?.dataProvider?.data as Data? }
    let end = Date() + restless
    turn(apart)
    var last = image(view)
    var (same, from) = (0, Frames.shown.count)
    while Date() < end {
        let begun = Date()
        turn(apart)
        let next = image(view)
        let isSame = pixels(next) == pixels(last)
        last = next
        if !isSame {
            (same, from) = (0, Frames.shown.count)
        } else if Date().timeIntervalSince(begun) < late {
            same += 1
        }
        if same >= looks, Frames.shown.count - from >= frames { return (last.pngData(), true) }
    }
    return (last.pngData(), false)
}

@MainActor func draw(_ window: UIWindow, _ host: UIHostingController<AnyView>) {
    let page = window.bounds.size
    // A small view is measured and drawn without the room that the screen keeps free at its top and bottom.
    host.safeAreaRegions = []
    host.view.setNeedsLayout()
    host.view.layoutIfNeeded()
    let wanted = host.sizeThatFits(in: page)
    let side = { (length: CGFloat, most: CGFloat) in length.isFinite && length >= 1 ? min(length.rounded(.up), most) : most }
    let size = CGSize(width: side(wanted.width, page.width), height: side(wanted.height, page.height))
    let isWhole = size == page

    func drawn(whole: Bool) -> (png: Data?, isAtRest: Bool) {
        host.safeAreaRegions = whole ? .all : []
        host.view.frame = CGRect(origin: .zero, size: whole ? page : size)
        host.view.setNeedsLayout()
        host.view.layoutIfNeeded()
        return rested(host.view)
    }
    // oso looks for the file beside the picture, which says that this one was still changing.
    func write(_ drawn: (png: Data?, isAtRest: Bool), _ path: String) {
        if !drawn.isAtRest { try? Data().write(to: URL(fileURLWithPath: path + ".moving")) }
        try? drawn.png?.write(to: URL(fileURLWithPath: path), options: .atomic)
    }

    // One that fills the page is a screen, and its own whole.
    let first = drawn(whole: isWhole)
    guard let png = first.png else { fail("the view could not be drawn") }
    if !first.isAtRest { try? Data().write(to: URL(fileURLWithPath: words[3] + ".moving")) }
    // Whole at once: oso takes it for drawn if it is there, whatever comes after.
    do { try png.write(to: URL(fileURLWithPath: words[3]), options: .atomic) } catch { fail("the picture could not be written") }
    // The others may not hold it back for long.
    Thread.detachNewThread {
        Thread.sleep(forTimeInterval: others)
        _exit(0)
    }
    write(isWhole ? first : drawn(whole: true), words[5])
    window.overrideUserInterfaceStyle = .dark
    let night = drawn(whole: isWhole)
    write(night, words[6])
    write(isWhole ? night : drawn(whole: true), words[7])
    // The app's code may have started threads and handlers of its own.
    _exit(0)
}

/// What the view stands on. An iPad's may turn either way.
final class Page: UIViewController {
    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        isWide == nil ? super.supportedInterfaceOrientations : .all
    }
}

final class Scene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { fail("the simulator gave no screen") }
        UIView.setAnimationsEnabled(false)
        let window = UIWindow(windowScene: scene)
        let page = Page()
        let host = UIHostingController(rootView: made())
        page.view.backgroundColor = .systemBackground
        host.view.backgroundColor = .systemBackground
        page.addChild(host)
        page.view.addSubview(host.view)
        host.didMove(toParent: page)
        host.view.frame = window.bounds
        window.overrideUserInterfaceStyle = .light
        window.rootViewController = page
        window.makeKeyAndVisible()
        self.window = window
        Frames.shown.begin()
        // A timer, as nothing sent to the main queue runs while it is in a turn of that queue.
        Timer.scheduledTimer(withTimeInterval: settling, repeats: false) { _ in
            MainActor.assumeIsolated {
                orient(window)
                draw(window, host)
            }
        }
    }
}

class Delegate: UIResponder, UIApplicationDelegate {
    func application(
        _ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = Scene.self
        return configuration
    }
}

/// An iPad's: the app may list one orientation alone, and is drawn either way.
final class TurningDelegate: Delegate {
    func application(
        _ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?
    ) -> UIInterfaceOrientationMask { .all }
}

// Before any of the app's code is loaded, so that Swift's own words on a crash go there too.
signal(SIGXFSZ, SIG_IGN)
var most = rlimit(rlim_cur: largest, rlim_max: largest)
setrlimit(RLIMIT_FSIZE, &most)
if let said = after("-OsoSaid").last {
    freopen(said, "w", stderr)
    setvbuf(stderr, nil, _IONBF, 0)
}
freopen("/dev/null", "w", stdout)
// A preview that crashes ends the program here: the system then writes no crash report for it.
for number in [SIGTRAP, SIGILL, SIGABRT, SIGSEGV, SIGBUS, SIGFPE] {
    signal(number) { _ in _exit(5) }
}
let delegate: AnyClass = isWide == nil ? Delegate.self : TurningDelegate.self
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(delegate))
