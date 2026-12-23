/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

import Carbon
import Cocoa
import InputMethodKit

func registerInputSource() -> Int32 {
    let status = TISRegisterInputSource(Bundle.main.bundleURL as CFURL)
    guard status == noErr else {
        NSLog("kizuki: TISRegisterInputSource failed: %d", status)
        return 1
    }
    return 0
}

func enableInputSources() -> Int32 {
    let filter = [kTISPropertyBundleID as String: Bundle.main.bundleIdentifier ?? ""]
    let list = TISCreateInputSourceList(filter as CFDictionary, true)?.takeRetainedValue()
    guard let sources = list as? [TISInputSource], !sources.isEmpty else {
        NSLog("kizuki: no registered input sources to enable")
        return 1
    }
    // A mode cannot be enabled before the input method that contains it.
    let modes = sources.filter { isInputMode($0) }
    let methods = sources.filter { !isInputMode($0) }
    var result: Int32 = 0
    for source in methods + modes {
        let status = TISEnableInputSource(source)
        if status != noErr {
            NSLog("kizuki: TISEnableInputSource failed: %d", status)
            result = 1
        }
    }
    return result
}

func isInputMode(_ source: TISInputSource) -> Bool {
    guard let type = TISGetInputSourceProperty(source, kTISPropertyInputSourceType) else {
        return false
    }
    return Unmanaged<CFString>.fromOpaque(type).takeUnretainedValue() == kTISTypeKeyboardInputMode
}

switch CommandLine.arguments.dropFirst().first {
case "register": exit(registerInputSource())
case "enable": exit(enableInputSources())
default: break
}

// Loaded here so that the first key press does not wait for it.
_ = ConversionDictionary.shared

guard let connectionName = Bundle.main.infoDictionary?["InputMethodConnectionName"] as? String,
    let server = IMKServer(name: connectionName, bundleIdentifier: Bundle.main.bundleIdentifier)
else {
    NSLog("kizuki: failed to start IMKServer")
    exit(1)
}

InputController.watchClicks()

withExtendedLifetime(server) {
    NSApplication.shared.run()
}
