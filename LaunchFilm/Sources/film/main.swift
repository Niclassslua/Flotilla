import Accelerate
import AppKit
import AVFoundation
import FilmKit
import SwiftUI

// film cues <out.json>                          sync points for scripts/soundtrack.py
// film still <out-dir> <frame>...                PNGs of single frames (motion-blurred)
// film sheet <out.png> [from] [to] [step]        contact sheet for review (sharp)
// film render <out.mov> [--from N] [--to N] [--scale S] [--preview]
// film total                                    the frame count (scripts/render-picture.sh splits on it)
// film size                                     the frame's width and height in points, as WxH

NSApplication.shared.appearance = NSAppearance(named: .darkAqua)

nonisolated(unsafe) var variant = Variant.formation

@MainActor
func image(_ t: Double, scale: CGFloat = 1) -> CGImage {
    let renderer = ImageRenderer(content: FilmView(t: t, variant: variant))
    renderer.scale = scale
    renderer.proposedSize = ProposedViewSize(variant.size)
    guard let image = renderer.cgImage else { fatalError("t=\(t) did not render") }
    return image
}

/// Premultiplied BGRA pixels of an image at a known size.
func pixels(_ img: CGImage, _ w: Int, _ h: Int) -> [UInt8] {
    var buf = [UInt8](repeating: 0, count: w * h * 4)
    buf.withUnsafeMutableBytes { raw in
        let ctx = CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)!
        ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))
    }
    return buf
}

/// How many shutter samples frame `f` needs: a tiny render a quarter-frame either side, and the
/// share of pixels that changed. Still frames and typing get one sample; moving panels up to 16.
@MainActor
func samples(for f: Int) -> Int {
    let pw = Int(variant.size.width * 0.1), ph = Int(variant.size.height * 0.1)
    let a = pixels(image(Double(f) - 0.25, scale: 0.1), pw, ph)
    let b = pixels(image(Double(f) + 0.25, scale: 0.1), pw, ph)
    var changed = 0
    for i in stride(from: 0, to: a.count, by: 4) {
        let d = abs(Int(a[i]) - Int(b[i])) + abs(Int(a[i + 1]) - Int(b[i + 1])) + abs(Int(a[i + 2]) - Int(b[i + 2]))
        if d > 36 { changed += 1 }
    }
    let share = Double(changed) / Double(pw * ph)
    return share < 0.002 ? 1 : min(16, max(4, Int((share * 900).rounded(.up))))
}

/// Frame `f` as a camera would expose it: `n` samples across a 180° shutter, averaged in float.
@MainActor
func exposed(_ f: Int, scale: CGFloat, n: Int) -> [UInt8] {
    let w = Int(variant.size.width * scale), h = Int(variant.size.height * scale)
    if n <= 1 { return pixels(image(Double(f), scale: scale), w, h) }
    var acc = [Float](repeating: 0, count: w * h * 4)
    for k in 0..<n {
        let t = Double(f) - 0.25 + 0.5 * (Double(k) + 0.5) / Double(n)
        let px = pixels(image(t, scale: scale), w, h)
        var fl = [Float](repeating: 0, count: px.count)
        vDSP_vfltu8(px, 1, &fl, 1, vDSP_Length(px.count))
        vDSP_vadd(acc, 1, fl, 1, &acc, 1, vDSP_Length(acc.count))
    }
    var inv = 1 / Float(n)
    vDSP_vsmul(acc, 1, &inv, &acc, 1, vDSP_Length(acc.count))
    // Dither before quantizing so soft gradients don't band. The pattern is the same every frame,
    // so it costs the encoder nothing (fresh noise per frame tripled the file size).
    acc.withUnsafeMutableBufferPointer { buf in
        for i in buf.indices { buf[i] += ditherPattern[i % ditherPattern.count] }
    }
    var lo: Float = 0, hi: Float = 255
    vDSP_vclip(acc, 1, &lo, &hi, &acc, 1, vDSP_Length(acc.count))
    var out = [UInt8](repeating: 0, count: acc.count)
    vDSP_vfixru8(acc, 1, &out, 1, vDSP_Length(acc.count))
    return out
}

let ditherPattern: [Float] = (0..<(1 << 16)).map { Float(rand(Double($0) * 1.618)) - 0.5 }

func cgImage(_ px: [UInt8], _ w: Int, _ h: Int) -> CGImage {
    let provider = CGDataProvider(data: Data(px) as CFData)!
    return CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                   space: CGColorSpace(name: CGColorSpace.sRGB)!,
                   bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue),
                   provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)!
}

func writePNG(_ image: CGImage, to url: URL) throws {
    try NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])!.write(to: url)
}

func option(_ name: String, in args: [String]) -> String? {
    guard let i = args.firstIndex(of: name), i + 1 < args.count else { return nil }
    return args[i + 1]
}

@MainActor
func render(to url: URL, from: Int, to: Int, scale: CGFloat, blur: Bool) async throws {
    try? FileManager.default.removeItem(at: url)
    let w = Int(variant.size.width * scale), h = Int(variant.size.height * scale)
    let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
    let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.proRes422HQ,
        AVVideoWidthKey: w,
        AVVideoHeightKey: h,
        AVVideoColorPropertiesKey: [
            AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
            AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
            AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
        ],
    ])
    input.expectsMediaDataInRealTime = false
    let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
        kCVPixelBufferWidthKey as String: w,
        kCVPixelBufferHeightKey as String: h,
    ])
    writer.add(input)
    writer.startWriting()
    writer.startSession(atSourceTime: .zero)

    let started = Date()
    var sampleTotal = 0
    for f in from..<to {
        let n = blur ? samples(for: f) : 1
        sampleTotal += n
        let px = exposed(f, scale: scale, n: n)
        while !input.isReadyForMoreMediaData { try await Task.sleep(for: .milliseconds(2)) }
        var buffer: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &buffer)
        guard let buffer else { fatalError("no pixel buffer") }
        CVPixelBufferLockBaseAddress(buffer, [])
        let base = CVPixelBufferGetBaseAddress(buffer)!.assumingMemoryBound(to: UInt8.self)
        let rowBytes = CVPixelBufferGetBytesPerRow(buffer)
        px.withUnsafeBytes { src in
            for y in 0..<h {
                memcpy(base + y * rowBytes, src.baseAddress! + y * w * 4, w * 4)
            }
        }
        CVPixelBufferUnlockBaseAddress(buffer, [])
        adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(f - from), timescale: CMTimeScale(Film.fps)))
        if (f - from) % 60 == 0 {
            print(String(format: "frame %4d / %d  samples %2d  (%.0fs)", f, to, n, Date().timeIntervalSince(started)))
        }
    }
    input.markAsFinished()
    await writer.finishWriting()
    if let error = writer.error { throw error }
    print(String(format: "rendered %d frames, %.1f samples/frame on average", to - from, Double(sampleTotal) / Double(to - from)))
}

let args = Array(CommandLine.arguments.dropFirst())
if let name = option("--variant", in: args) {
    guard let v = Variant(rawValue: name) else { print("unknown variant \(name)"); exit(2) }
    variant = v
}
switch args.first {
case "cues":
    let payload: [String: Any] = ["fps": Film.fps, "bpm": variant.bpm, "total": variant.total, "cues": variant.cues, "acts": variant.acts]
    let data = try JSONSerialization.data(withJSONObject: payload, options: [.prettyPrinted, .sortedKeys])
    try data.write(to: URL(fileURLWithPath: args[1]))

case "still":
    let dir = URL(fileURLWithPath: args[1])
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    for f in args.dropFirst(2).compactMap({ Int($0) }) {
        let n = samples(for: f)
        let img = cgImage(exposed(f, scale: 1, n: n), Int(variant.size.width), Int(variant.size.height))
        try writePNG(img, to: dir.appendingPathComponent(String(format: "frame-%04d.png", f)))
        print("frame \(f): \(n) samples")
    }

case "sheet":
    let from = args.count > 2 ? Int(args[2])! : 0
    let to = args.count > 3 ? Int(args[3])! : variant.total
    let step = args.count > 4 ? Int(args[4])! : 30
    let frames = Array(stride(from: from, to: to, by: step))
    let tall = variant.size.height > variant.size.width
    let cols = tall ? 8 : 4, tw = tall ? 240 : 480, th = tall ? 427 : 270, label = 22
    let rows = (frames.count + cols - 1) / cols
    let ctx = CGContext(
        data: nil, width: cols * tw, height: rows * (th + label), bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    ctx.setFillColor(NSColor.black.cgColor)
    ctx.fill(CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height))
    NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
    for (i, f) in frames.enumerated() {
        let x = (i % cols) * tw, y = ctx.height - (i / cols + 1) * (th + label)
        ctx.draw(image(Double(f), scale: 0.25), in: CGRect(x: x, y: y, width: tw, height: th))
        NSAttributedString(string: " \(f)  \(variant == .formation ? Act.at(Double(f)).rawValue : variant.rawValue)", attributes: [
            .font: NSFont.monospacedSystemFont(ofSize: 13, weight: .regular), .foregroundColor: NSColor.white,
        ]).draw(at: CGPoint(x: x + 4, y: y + th + 3))
    }
    try writePNG(ctx.makeImage()!, to: URL(fileURLWithPath: args[1]))

case "total":
    print(variant.total)

case "size":
    print("\(Int(variant.size.width))x\(Int(variant.size.height))")

case "render":
    let from = option("--from", in: args).flatMap(Int.init) ?? 0
    let to = option("--to", in: args).flatMap(Int.init) ?? variant.total
    let scale = option("--scale", in: args).flatMap(Double.init).map { CGFloat($0) } ?? 1
    try await render(to: URL(fileURLWithPath: args[1]), from: from, to: to, scale: scale, blur: !args.contains("--preview"))

default:
    print("usage: film cues|still|sheet|render …")
    exit(2)
}
