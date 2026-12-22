/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

import Cocoa

@MainActor
final class CandidateWindow {
    static let shared = CandidateWindow()

    private let panel: NSPanel
    private let view = CandidateView()

    private init() {
        panel = NSPanel(
            contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered,
            defer: true)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        // The input method is never the active application.
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.contentView = view
    }

    /// `lineRect` is the line being edited, in screen coordinates.
    func show(_ list: CandidateList, lineRect: NSRect, level: NSWindow.Level) {
        view.list = list
        let size = view.fittingSize
        panel.setFrame(
            NSRect(origin: Self.origin(for: size, lineRect: lineRect), size: size), display: true)
        panel.invalidateShadow()
        panel.level = level
        panel.orderFrontRegardless()
    }

    func hide() {
        panel.orderOut(nil)
    }

    private static func origin(for size: NSSize, lineRect: NSRect) -> NSPoint {
        let gap: CGFloat = 4
        var origin = NSPoint(x: lineRect.minX, y: lineRect.minY - gap - size.height)
        let screen =
            NSScreen.screens.first { NSMouseInRect(lineRect.origin, $0.frame, false) }
            ?? NSScreen.main
        guard let visible = screen?.visibleFrame else { return origin }
        if origin.y < visible.minY {
            origin.y = lineRect.maxY + gap
        }
        origin.x = max(visible.minX, min(origin.x, visible.maxX - size.width))
        return origin
    }
}

private final class CandidateView: NSView {
    private static let padding: CGFloat = 5
    private static let rowInset: CGFloat = 7
    private static let rowHeight: CGFloat = 24
    private static let footerHeight: CGFloat = 18
    private static let keyWidth: CGFloat = 18
    private static let minWidth: CGFloat = 96
    private static let textFont = NSFont.systemFont(ofSize: 15)
    private static let keyFont = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)

    var list = CandidateList(items: [], selected: 0, position: 0, total: 0) {
        didSet { needsDisplay = true }
    }

    override var isFlipped: Bool { true }

    override var fittingSize: NSSize {
        let textWidth =
            list.items.map { ($0.text as NSString).size(withAttributes: [.font: Self.textFont]).width }
            .max() ?? 0
        let width = 2 * (Self.padding + Self.rowInset) + Self.keyWidth + textWidth
        return NSSize(
            width: max(Self.minWidth, width.rounded(.up)),
            height: 2 * Self.padding + CGFloat(list.items.count) * Self.rowHeight
                + Self.footerHeight)
    }

    override func draw(_ dirtyRect: NSRect) {
        let frame = NSBezierPath(
            roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8)
        NSColor.windowBackgroundColor.setFill()
        frame.fill()
        NSColor.separatorColor.setStroke()
        frame.stroke()

        var row = NSRect(
            x: Self.padding, y: Self.padding, width: bounds.width - 2 * Self.padding,
            height: Self.rowHeight)
        for (index, item) in list.items.enumerated() {
            let selected = index == list.selected
            if selected {
                NSColor.selectedContentBackgroundColor.setFill()
                NSBezierPath(roundedRect: row, xRadius: 5, yRadius: 5).fill()
            }
            let textColor: NSColor = selected ? .alternateSelectedControlTextColor : .labelColor
            let keyColor: NSColor =
                selected ? .alternateSelectedControlTextColor : .secondaryLabelColor
            let x = row.minX + Self.rowInset
            draw(item.key, at: x, centeredIn: row, font: Self.keyFont, color: keyColor)
            draw(
                item.text, at: x + Self.keyWidth, centeredIn: row, font: Self.textFont,
                color: textColor)
            row.origin.y += Self.rowHeight
        }

        let position = "\(list.position + 1)/\(list.total)"
        let width = (position as NSString).size(withAttributes: [.font: Self.keyFont]).width
        row.size.height = Self.footerHeight
        draw(
            position, at: row.maxX - Self.rowInset - width, centeredIn: row, font: Self.keyFont,
            color: .secondaryLabelColor)
    }

    private func draw(
        _ text: String, at x: CGFloat, centeredIn row: NSRect, font: NSFont, color: NSColor
    ) {
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        let height = (text as NSString).size(withAttributes: attributes).height
        (text as NSString).draw(
            at: NSPoint(x: x, y: row.midY - height / 2), withAttributes: attributes)
    }
}
