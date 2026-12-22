/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

import Cocoa
import InputMethodKit

@objc(InputController)
final class InputController: IMKInputController {
    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        false
    }
}
