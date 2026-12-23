/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

import Carbon
import Cocoa

extension KizukiKeyEvent {
    init(_ event: NSEvent) {
        self.init()
        let flags = event.modifierFlags
        if flags.contains(.control) { modifiers |= KizukiModifiers(KIZUKI_MODIFIER_CTRL) }
        if flags.contains(.option) { modifiers |= KizukiModifiers(KIZUKI_MODIFIER_ALT) }
        if flags.contains(.command) { modifiers |= KizukiModifiers(KIZUKI_MODIFIER_META) }
        time_ms = event.isARepeat ? 0 : UInt64(event.timestamp * 1000)

        switch Int(event.keyCode) {
        case kVK_Space: key = KizukiKey(KIZUKI_KEY_SPACE)
        case kVK_Return, kVK_ANSI_KeypadEnter: key = KizukiKey(KIZUKI_KEY_ENTER)
        case kVK_Delete: key = KizukiKey(KIZUKI_KEY_BACKSPACE)
        case kVK_Escape: key = KizukiKey(KIZUKI_KEY_ESCAPE)
        case kVK_Tab: key = KizukiKey(KIZUKI_KEY_TAB)
        case kVK_UpArrow: key = KizukiKey(KIZUKI_KEY_UP)
        case kVK_DownArrow: key = KizukiKey(KIZUKI_KEY_DOWN)
        case kVK_LeftArrow: key = KizukiKey(KIZUKI_KEY_LEFT)
        case kVK_RightArrow: key = KizukiKey(KIZUKI_KEY_RIGHT)
        case kVK_JIS_Kana: key = KizukiKey(KIZUKI_KEY_KANA)
        case kVK_JIS_Eisu: key = KizukiKey(KIZUKI_KEY_EISU)
        default:
            // In events delivered to an input method, `charactersIgnoringModifiers` ignores Shift too.
            // With Control, `characters` is a control character.
            let characters =
                flags.contains(.control) ? event.charactersIgnoringModifiers : event.characters
            if let scalar = characters?.unicodeScalars.first, scalar.isPrintable {
                key = KizukiKey(KIZUKI_KEY_CHAR)
                character = scalar.withLetterCase(shifted: flags.contains(.shift)).value
            } else {
                key = KizukiKey(KIZUKI_KEY_OTHER)
            }
        }
    }
}

extension Unicode.Scalar {
    /// AppKit reports function keys as private use characters.
    fileprivate var isPrintable: Bool {
        switch properties.generalCategory {
        case .control, .privateUse, .unassigned: return false
        default: return true
        }
    }

    /// Takes the case of ASCII letters from Shift alone, so that Caps Lock has no effect.
    fileprivate func withLetterCase(shifted: Bool) -> Unicode.Scalar {
        guard isASCII, properties.isAlphabetic else { return self }
        return Unicode.Scalar(shifted ? value & ~0x20 : value | 0x20) ?? self
    }
}
