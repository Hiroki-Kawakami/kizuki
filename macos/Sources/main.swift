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

if CommandLine.arguments.dropFirst().first == "register" {
    exit(registerInputSource())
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
