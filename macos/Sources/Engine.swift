/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

import Foundation

final class ConversionDictionary {
    static let shared: ConversionDictionary? = {
        guard let path = Bundle.main.path(forResource: "kizuki", ofType: "dict") else {
            NSLog("kizuki: kizuki.dict is not in the bundle")
            return nil
        }
        return ConversionDictionary(path: path)
    }()

    fileprivate let handle: OpaquePointer

    private init?(path: String) {
        var error = [CChar](repeating: 0, count: 256)
        guard let handle = kizuki_dictionary_load(path, &error, error.count) else {
            NSLog("kizuki: failed to load %@: %@", path, String(cString: error))
            return nil
        }
        self.handle = handle
        if !kizuki_dictionary_set_user_path(handle, Self.userDictionaryPath) {
            NSLog("kizuki: cannot use %@", Self.userDictionaryPath)
        }
        if !kizuki_dictionary_set_history_path(handle, Self.historyPath) {
            NSLog("kizuki: cannot use %@", Self.historyPath)
        }
        if !kizuki_dictionary_set_log_path(handle, Self.logPath) {
            NSLog("kizuki: cannot use %@", Self.logPath)
        }
        kizuki_dictionary_set_logging(handle, isLogging)
    }

    var isLogging: Bool {
        get { UserDefaults.standard.bool(forKey: Self.loggingKey) }
        set {
            UserDefaults.standard.set(newValue, forKey: Self.loggingKey)
            kizuki_dictionary_set_logging(handle, newValue)
        }
    }

    deinit {
        kizuki_dictionary_free(handle)
    }

    private static let userDictionaryPath = URL.applicationSupportDirectory
        .appending(path: "Kizuki/user-dictionary.tsv").path(percentEncoded: false)
    private static let historyPath = URL.applicationSupportDirectory
        .appending(path: "Kizuki/history.tsv").path(percentEncoded: false)
    private static let logPath = URL.applicationSupportDirectory
        .appending(path: "Kizuki/log").path(percentEncoded: false)
    private static let loggingKey = "LogConversions"
}

enum InputMode {
    case direct
    case kana
}

struct PreeditSegment {
    enum Kind {
        case converted
        case composing
        case romaji
        case label
    }

    let text: String
    let kind: Kind
}

struct CandidateList {
    let items: [(key: String, text: String)]
    let selected: Int
    let position: Int
    let total: Int
}

struct EngineOutput {
    let consumed: Bool
    let needsText: Bool
    let mode: InputMode
    let replaces: String
    let commit: String
    let preedit: [PreeditSegment]
    let candidates: CandidateList?
    let error: String
}

final class Engine {
    private let handle: OpaquePointer

    init(dictionary: ConversionDictionary) {
        handle = kizuki_engine_new(dictionary.handle)
    }

    deinit {
        kizuki_engine_free(handle)
    }

    func handle(_ event: KizukiKeyEvent) -> EngineOutput {
        EngineOutput(kizuki_engine_handle(handle, event).pointee)
    }

    func supplyText(selected: String, before: String) -> EngineOutput {
        var (selected, before) = (selected, before)
        return selected.withUTF8 { selected in
            before.withUTF8 { before in
                let selected = KizukiStr(ptr: selected.baseAddress, len: selected.count)
                let before = KizukiStr(ptr: before.baseAddress, len: before.count)
                return EngineOutput(kizuki_engine_supply_text(handle, selected, before).pointee)
            }
        }
    }

    func commit() -> EngineOutput {
        EngineOutput(kizuki_engine_commit(handle).pointee)
    }

    func forgetContext() {
        kizuki_engine_forget_context(handle)
    }

    func setMode(_ mode: InputMode) -> EngineOutput {
        let raw = mode == .direct ? KIZUKI_MODE_DIRECT : KIZUKI_MODE_KANA
        return EngineOutput(kizuki_engine_set_mode(handle, KizukiMode(raw)).pointee)
    }
}

extension EngineOutput {
    fileprivate init(_ raw: KizukiOutput) {
        consumed = raw.consumed
        needsText = raw.needs_text
        mode = Int(raw.mode) == Int(KIZUKI_MODE_DIRECT) ? .direct : .kana
        replaces = String(raw.replaces)
        commit = String(raw.commit)
        error = String(raw.error)
        preedit = UnsafeBufferPointer(start: raw.preedit, count: raw.preedit_len).map {
            PreeditSegment(text: String($0.text), kind: PreeditSegment.Kind($0.kind))
        }
        candidates =
            raw.candidates_len == 0
            ? nil
            : CandidateList(
                items: UnsafeBufferPointer(start: raw.candidates, count: raw.candidates_len).map {
                    (key: Unicode.Scalar($0.key).map(String.init) ?? "", text: String($0.text))
                },
                selected: raw.candidate_selected,
                position: raw.candidate_position,
                total: raw.candidate_total)
    }
}

extension PreeditSegment.Kind {
    fileprivate init(_ raw: KizukiSegmentKind) {
        switch Int(raw) {
        case Int(KIZUKI_SEGMENT_CONVERTED): self = .converted
        case Int(KIZUKI_SEGMENT_ROMAJI): self = .romaji
        case Int(KIZUKI_SEGMENT_LABEL): self = .label
        default: self = .composing
        }
    }
}

extension String {
    fileprivate init(_ raw: KizukiStr) {
        self.init(decoding: UnsafeBufferPointer(start: raw.ptr, count: raw.len), as: UTF8.self)
    }
}
