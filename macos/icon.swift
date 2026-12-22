/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

// Draws the menu bar icons as PDF files into the directory given as the first argument.

import AppKit

func drawIcon(_ text: String, to url: URL) {
    var box = CGRect(x: 0, y: 0, width: 22, height: 16)
    guard let context = CGContext(url as CFURL, mediaBox: &box, nil) else {
        fatalError("cannot write \(url.path)")
    }
    context.beginPDFPage(nil)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    NSColor.black.set()
    let frame = NSBezierPath(
        roundedRect: box.insetBy(dx: 1.5, dy: 0.75), xRadius: 3, yRadius: 3)
    frame.lineWidth = 1.5
    frame.stroke()

    let line = CTLineCreateWithAttributedString(
        NSAttributedString(
            string: text, attributes: [.font: NSFont.systemFont(ofSize: 11, weight: .semibold)]))
    let glyphs = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
    context.textPosition = CGPoint(x: box.midX - glyphs.midX, y: box.midY - glyphs.midY)
    CTLineDraw(line, context)
    context.endPDFPage()
    context.closePDF()
}

let directory = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
drawIcon("あ", to: directory.appendingPathComponent("kana.pdf"))
drawIcon("A", to: directory.appendingPathComponent("eisu.pdf"))
