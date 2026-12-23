/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

import Carbon
import Cocoa
import InputMethodKit

extension InputMode {
    fileprivate static let directIdentifier = "net.hkawakami.inputmethod.kizuki.Roman"
    fileprivate static let kanaIdentifier = "net.hkawakami.inputmethod.kizuki.Japanese"

    fileprivate init?(identifier: String) {
        switch identifier {
        case Self.directIdentifier: self = .direct
        case Self.kanaIdentifier: self = .kana
        default: return nil
        }
    }

    fileprivate var identifier: String {
        self == .direct ? Self.directIdentifier : Self.kanaIdentifier
    }
}

@objc(InputController)
final class InputController: IMKInputController {
    private static let noReplacement = NSRange(location: NSNotFound, length: NSNotFound)
    private static let maxTextLength = 500

    private let engine = ConversionDictionary.shared.map(Engine.init)
    private var systemMode: InputMode?
    private var hasMarkedText = false
    private var seenClicks = 0

    private static var clicks = 0
    private static var clickMonitor: Any?

    /// A click may move the cursor, which input methods are not told about.
    static func watchClicks() {
        clickMonitor = NSEvent.addGlobalMonitorForEvents(matching: .leftMouseDown) { _ in
            clicks += 1
        }
        if clickMonitor == nil {
            NSLog("kizuki: cannot watch mouse clicks")
        }
    }

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let engine, let event, event.type == .keyDown,
            let client = sender as? IMKTextInput
        else { return false }
        if seenClicks != Self.clicks {
            seenClicks = Self.clicks
            engine.forgetContext()
        }
        let output = engine.handle(KizukiKeyEvent(event))
        apply(output, to: client)
        if output.needsText {
            supplyText(to: engine, from: client)
        }
        return output.consumed
    }

    private func supplyText(to engine: Engine, from client: IMKTextInput) {
        var selection = client.selectedRange()
        if hasMarkedText {
            selection = NSRange(location: client.markedRange().location, length: 0)
        }
        guard selection.location != NSNotFound else {
            apply(engine.supplyText(selected: "", before: ""), to: client)
            return
        }
        func text(_ range: NSRange) -> String {
            guard range.length > 0 else { return "" }
            return client.attributedSubstring(from: range)?.string ?? ""
        }
        let start = max(0, selection.location - Self.maxTextLength)
        let before = text(NSRange(location: start, length: selection.location - start))
        let selected = text(
            NSRange(
                location: selection.location, length: min(selection.length, Self.maxTextLength)))
        // Without this, what is before a selection that cannot be read would be replaced.
        let isReadable = selection.length == 0 || !selected.isEmpty
        let output = engine.supplyText(selected: selected, before: isReadable ? before : "")
        let length = output.replaces.utf16.count
        let end = NSMaxRange(selection)
        if length > 0, hasMarkedText {
            // Applications differ in what a replacement range means while there is marked text.
            client.setMarkedText(
                "", selectionRange: NSRange(location: 0, length: 0),
                replacementRange: Self.noReplacement)
            hasMarkedText = false
        }
        apply(output, to: client, replacing: NSRange(location: end - length, length: length))
    }

    override func setValue(_ value: Any!, forTag tag: Int, client sender: Any!) {
        if tag == kTextServiceInputModePropertyTag, let identifier = value as? String,
            let mode = InputMode(identifier: identifier)
        {
            systemMode = mode
            if let engine, let client = sender as? IMKTextInput {
                apply(engine.setMode(mode), to: client)
            }
        }
        super.setValue(value, forTag: tag, client: sender)
    }

    override func commitComposition(_ sender: Any!) {
        guard let engine, let client = sender as? IMKTextInput else { return }
        apply(engine.commit(), to: client)
    }

    override func deactivateServer(_ sender: Any!) {
        commitComposition(sender)
        super.deactivateServer(sender)
    }

    override func menu() -> NSMenu! {
        let menu = NSMenu()
        guard let dictionary = ConversionDictionary.shared else { return menu }
        let item = NSMenuItem(
            title: "変換ログを記録", action: #selector(toggleLogging(_:)), keyEquivalent: "")
        item.target = self
        item.state = dictionary.isLogging ? .on : .off
        menu.addItem(item)
        return menu
    }

    @objc private func toggleLogging(_ sender: Any?) {
        ConversionDictionary.shared?.isLogging.toggle()
    }

    override func hidePalettes() {
        MainActor.assumeIsolated { CandidateWindow.shared.hide() }
        super.hidePalettes()
    }

    private func apply(
        _ output: EngineOutput, to client: IMKTextInput, replacing range: NSRange = noReplacement
    ) {
        var range = output.replaces.isEmpty ? Self.noReplacement : range
        if !output.error.isEmpty {
            NSLog("kizuki: user data: %@", output.error)
        }
        if !output.commit.isEmpty {
            client.insertText(output.commit, replacementRange: range)
            range = Self.noReplacement
            hasMarkedText = false
        }
        if !output.preedit.isEmpty || hasMarkedText {
            let text = Self.markedText(output.preedit)
            client.setMarkedText(
                text, selectionRange: NSRange(location: text.length, length: 0),
                replacementRange: range)
            hasMarkedText = !output.preedit.isEmpty
        }
        updateCandidates(output.candidates, client: client)
        if output.mode != systemMode {
            systemMode = output.mode
            client.selectMode(output.mode.identifier)
        }
    }

    private func updateCandidates(_ list: CandidateList?, client: IMKTextInput) {
        guard let list else {
            MainActor.assumeIsolated { CandidateWindow.shared.hide() }
            return
        }
        var lineRect = NSRect.zero
        client.attributes(forCharacterIndex: 0, lineHeightRectangle: &lineRect)
        let level = NSWindow.Level(rawValue: Int(client.windowLevel()) + 1)
        MainActor.assumeIsolated {
            CandidateWindow.shared.show(list, lineRect: lineRect, level: level)
        }
    }

    private static func markedText(_ preedit: [PreeditSegment]) -> NSAttributedString {
        let text = NSMutableAttributedString()
        var clause = 0
        var previous: PreeditSegment.Kind?
        for segment in preedit {
            // Pending romaji belongs to the input it follows.
            if let previous, previous != segment.kind,
                segment.kind != .romaji || previous == .label
            {
                clause += 1
            }
            previous = segment.kind
            let underline: NSUnderlineStyle = segment.kind == .converted ? .thick : .single
            text.append(
                NSAttributedString(
                    string: segment.text,
                    attributes: [
                        .underlineStyle: underline.rawValue,
                        .markedClauseSegment: clause,
                    ]))
        }
        return text
    }
}
