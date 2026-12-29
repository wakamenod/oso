// oso's drawing program (ADR 0360, step 6). oso compiles it, puts it in the place of the app's own program in a copy
// of the built app, and starts it once for each picture. It loads the app's code, draws one preview to a PNG and ends.
// It shows no window.
//
//     draw LIBRARY FUNCTION PICTURE SCALE WHOLE DARK DARK_WHOLE [-OsoFirst FRAMEWORK]… -AppleLanguages (LANGUAGE)
//
// AppKit reads the last two itself. A FRAMEWORK is loaded before the LIBRARY, which then gets it by its name.
//
// PICTURE gets the view at its own size, and WHOLE then the page with the view in its middle. The other two are the
// same in dark mode. It ends with 0 once PICTURE is written, also if one of the others is not. Else it says why on its error output, and ends with 3, with 4 if the
// app has no such function, as one inside `#if os(iOS)`, or with 5 if the preview crashed.
import AppKit
import Metal
import QuartzCore
import SwiftUI

/// The room a view is offered, in points: a view that takes all it gets is this large.
let page = CGSize(width: 800, height: 600)
/// How long a view has to fetch what it shows. There is no sign that says when one is ready.
let settling = 0.5
/// How long the pictures after the first have, in seconds.
let others = 2.0

func fail(_ why: String, _ code: Int32 = 3) -> Never {
    FileHandle.standardError.write(Data("oso: \(why)\n".utf8))
    _exit(code)
}

/// A window that is never shown and says the display's scale, so that text and images are sharp.
final class Page: NSWindow {
    var scale: CGFloat = 1
    override var backingScaleFactor: CGFloat { scale }
    // And that it is the one in use, so that controls have their colours.
    override var isKeyWindow: Bool { true }
    override var isMainWindow: Bool { true }
}

/// The size the preview has got, once it is known.
final class Room: ObservableObject {
    @Published var size: CGSize?
}

/// The preview, the same one before and after it has its size, so that it appears once.
struct Shown: View {
    let view: AnyView
    @ObservedObject var room: Room

    var body: some View {
        view.frame(width: room.size?.width, height: room.size?.height)
            .background(Color(nsColor: .windowBackgroundColor))
    }
}

@MainActor func turn(_ seconds: Double) {
    RunLoop.main.run(until: Date() + seconds)
}

/// Draws `layer` as it is on a screen. `cacheDisplay` would lose sidebars, tabs and blended colours, and
/// `ImageRenderer` cannot draw a text field.
@MainActor func picture(of layer: CALayer, _ size: CGSize, _ scale: CGFloat) -> CGImage? {
    let (width, height) = (Int((size.width * scale).rounded(.up)), Int((size.height * scale).rounded(.up)))
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let about = MTLTextureDescriptor.texture2DDescriptor(
        pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
    about.usage = [.renderTarget, .shaderRead]
    about.storageMode = .shared
    guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue(),
        let texture = device.makeTexture(descriptor: about)
    else { return nil }
    let renderer = CARenderer(
        mtlTexture: texture,
        options: [kCARendererColorSpace: space, kCARendererMetalCommandQueue: queue])
    let root = CALayer()
    root.frame = CGRect(x: 0, y: 0, width: width, height: height)
    layer.removeFromSuperlayer()
    layer.anchorPoint = .zero
    layer.position = .zero
    layer.setAffineTransform(CGAffineTransform(scaleX: scale, y: scale))
    root.addSublayer(layer)
    renderer.layer = root
    renderer.bounds = root.frame
    CATransaction.flush()
    renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
    renderer.addUpdate(renderer.bounds)
    renderer.render()
    renderer.endFrame()
    guard let end = queue.makeCommandBuffer() else { return nil }
    end.commit()
    end.waitUntilCompleted()
    // The texture's first row is the picture's last.
    let row = width * 4
    var pixels = Data(count: row * height)
    pixels.withUnsafeMutableBytes { bytes in
        for y in 0..<height {
            texture.getBytes(
                bytes.baseAddress! + (height - 1 - y) * row, bytesPerRow: row,
                from: MTLRegionMake2D(0, y, width, 1), mipmapLevel: 0)
        }
    }
    let order = CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
    return CGDataProvider(data: pixels as CFData).flatMap {
        CGImage(
            width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: row,
            space: space, bitmapInfo: CGBitmapInfo(rawValue: order), provider: $0, decode: nil,
            shouldInterpolate: false, intent: .defaultIntent)
    }
}

/// Whether no other file was loaded for the framework at `path`: a picture of the old code would be no picture.
func isAlone(_ path: String) -> Bool {
    let parts = path.split(separator: "/")
    guard let framework = parts.last(where: { $0.hasSuffix(".framework") }), let name = parts.last else { return false }
    // Also under another of its names, as `Kit.framework/Kit` and `Kit.framework/Versions/A/Kit`.
    let loaded = (0..<_dyld_image_count()).filter {
        let parts = String(cString: _dyld_get_image_name($0)).split(separator: "/")
        return parts.last == name && parts.contains(framework)
    }
    return loaded.count == 1
}

@MainActor func draw() {
    let words = CommandLine.arguments
    guard words.count >= 8, words[2].hasPrefix("oso_preview_"), let scale = Double(words[4]), (1...4).contains(scale) else {
        fail("it was started wrongly")
    }
    // A framework that oso built again: loaded first, it is the one that the app's library gets by its name.
    let first = zip(words, words.dropFirst()).filter { $0.0 == "-OsoFirst" }.map(\.1)
    for library in first where dlopen(library, RTLD_NOW) == nil { fail(String(cString: dlerror())) }
    guard let app = dlopen(words[1], RTLD_NOW) else { fail(String(cString: dlerror())) }
    for library in first where !isAlone(library) { fail("the build's own library was loaded too") }
    guard let function = dlsym(app, words[2]) else { fail("the app has no such preview", 4) }
    typealias Make = @convention(c) (UnsafeMutableRawPointer) -> Void
    NSApplication.shared.setActivationPolicy(.prohibited)
    let light = NSAppearance(named: .aqua)
    NSApp.appearance = light
    var given: AnyView?
    withUnsafeMutablePointer(to: &given) { unsafeBitCast(function, to: Make.self)(UnsafeMutableRawPointer($0)) }
    guard let made = given else { fail("the preview gave no view") }
    // SwiftUI's own controls ask here and not the window.
    let view = AnyView(made.environment(\.controlActiveState, .key))

    let room = Room()
    let controller = NSHostingController(rootView: Shown(view: view, room: room))
    controller.sizingOptions = []
    let host = controller.view
    let window = Page(
        contentRect: CGRect(origin: .zero, size: page), styleMask: .borderless, backing: .buffered, defer: true)
    window.scale = scale
    window.isReleasedWhenClosed = false
    window.appearance = light
    window.contentView = host
    host.wantsLayer = true
    host.viewDidChangeBackingProperties()
    // It stands on the whole page to fetch what it shows, and then gets its own size.
    host.layoutSubtreeIfNeeded()
    turn(settling)
    let wanted = controller.sizeThatFits(in: page)
    let side = { (length: CGFloat, most: CGFloat) in length.isFinite && length >= 1 ? min(length, most) : most }
    let size = CGSize(width: side(wanted.width, page.width), height: side(wanted.height, page.height))
    func drawn(_ size: CGSize) -> Data? {
        room.size = size
        window.setContentSize(size)
        host.layoutSubtreeIfNeeded()
        turn(0.05)
        host.layoutSubtreeIfNeeded()
        CATransaction.flush()
        guard let layer = host.layer, let image = picture(of: layer, size, scale) else { return nil }
        return NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
    }
    guard let png = drawn(size) else { fail("the view could not be drawn") }
    // Whole at once: oso takes it for drawn if it is there, whatever comes after.
    do { try png.write(to: URL(fileURLWithPath: words[3]), options: .atomic) } catch { fail("the picture could not be written") }
    // The others may not hold it back for long.
    Thread.detachNewThread {
        Thread.sleep(forTimeInterval: others)
        _exit(0)
    }
    func write(_ png: Data?, _ path: String) { try? png?.write(to: URL(fileURLWithPath: path), options: .atomic) }
    // One that fills the page is its own whole.
    write(size == page ? png : drawn(page), words[5])
    let dark = NSAppearance(named: .darkAqua)
    NSApp.appearance = dark
    window.appearance = dark
    let night = drawn(size)
    write(night, words[6])
    write(size == page ? night : drawn(page), words[7])
    fflush(stdout)
    // The app's code may have started threads and handlers of its own.
    _exit(0)
}

// A preview that crashes ends the program here, after Swift's own words on the error output: the system then
// writes no crash report for it.
for number in [SIGTRAP, SIGILL, SIGABRT, SIGSEGV, SIGBUS, SIGFPE] {
    signal(number) { _ in _exit(5) }
}
MainActor.assumeIsolated { draw() }
