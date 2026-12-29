// oso's drawing program for the iPhone (ADR 0360, step 7). oso compiles it, puts it in the place of the app's own program
// in a copy of the built app, and starts it once for each picture in a simulator of its own, which shows no window. It
// loads the app's code, draws one preview to a PNG and ends.
//
//     draw LIBRARY FUNCTION PICTURE SCALE WHOLE DARK DARK_WHOLE [-OsoFirst FRAMEWORK]… -AppleLanguages (LANGUAGE)
//         -OsoSaid FILE
//
// They are as in the Mac's program, `draw.swift`, but: the LIBRARY is the one of its name beside this program, the SCALE is
// the device's own, the page is the device's screen, and FILE gets the errors, as `simctl` gives back neither all of them
// nor how it ended.
import MachO
import SwiftUI
import UIKit

/// How long a view has to fetch what it shows. There is no sign that says when one is ready.
let settling = 0.5
/// How long the pictures after the first have, in seconds.
let others = 4.0
/// How far apart two pictures are that must be the same, and how long that is tried.
let apart = 0.1
let restless = 0.7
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

/// `view` as it is on the screen, in sRGB with 8 bits.
@MainActor func image(_ view: UIView) -> UIImage {
    let format = UIGraphicsImageRendererFormat(for: view.traitCollection)
    format.preferredRange = .standard
    return UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { _ in
        view.drawHierarchy(in: view.bounds, afterScreenUpdates: true)
    }
}

/// The picture of `view` once it is at rest: two in a row are the same. The glass of a bar turns dark some time after the
/// rest, by the system's own drawing, which no animation of the app's says. One that never rests gives its last.
@MainActor func rested(_ view: UIView) -> Data? {
    let pixels = { (image: UIImage) in image.cgImage?.dataProvider?.data as Data? }
    let end = Date() + restless
    turn(apart)
    var last = image(view)
    while Date() < end {
        turn(apart)
        let next = image(view)
        let same = pixels(next) == pixels(last)
        last = next
        if same { break }
    }
    return last.pngData()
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

    func drawn(whole: Bool) -> Data? {
        host.safeAreaRegions = whole ? .all : []
        host.view.frame = CGRect(origin: .zero, size: whole ? page : size)
        host.view.setNeedsLayout()
        host.view.layoutIfNeeded()
        return rested(host.view)
    }
    func write(_ png: Data?, _ path: String) { try? png?.write(to: URL(fileURLWithPath: path), options: .atomic) }

    // One that fills the page is a screen, and its own whole.
    guard let png = drawn(whole: isWhole) else { fail("the view could not be drawn") }
    // Whole at once: oso takes it for drawn if it is there, whatever comes after.
    do { try png.write(to: URL(fileURLWithPath: words[3]), options: .atomic) } catch { fail("the picture could not be written") }
    // The others may not hold it back for long.
    Thread.detachNewThread {
        Thread.sleep(forTimeInterval: others)
        _exit(0)
    }
    write(isWhole ? png : drawn(whole: true), words[5])
    window.overrideUserInterfaceStyle = .dark
    let night = drawn(whole: isWhole)
    write(night, words[6])
    write(isWhole ? night : drawn(whole: true), words[7])
    // The app's code may have started threads and handlers of its own.
    _exit(0)
}

final class Scene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { fail("the simulator gave no screen") }
        UIView.setAnimationsEnabled(false)
        let window = UIWindow(windowScene: scene)
        let page = UIViewController()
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
        // A timer, as nothing sent to the main queue runs while it is in a turn of that queue.
        Timer.scheduledTimer(withTimeInterval: settling, repeats: false) { _ in
            MainActor.assumeIsolated { draw(window, host) }
        }
    }
}

final class Delegate: UIResponder, UIApplicationDelegate {
    func application(
        _ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = Scene.self
        return configuration
    }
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
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(Delegate.self))
