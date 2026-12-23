/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

#ifndef KIZUKI_H
#define KIZUKI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct KizukiDictionary KizukiDictionary;
typedef struct KizukiEngine KizukiEngine;

/* UTF-8, not NUL-terminated. */
typedef struct {
    const uint8_t *ptr;
    size_t len;
} KizukiStr;

typedef uint32_t KizukiKey;
enum {
    KIZUKI_KEY_OTHER = 0,
    KIZUKI_KEY_CHAR = 1,
    KIZUKI_KEY_SPACE = 2,
    KIZUKI_KEY_ENTER = 3,
    KIZUKI_KEY_BACKSPACE = 4,
    KIZUKI_KEY_ESCAPE = 5,
    KIZUKI_KEY_UP = 6,
    KIZUKI_KEY_DOWN = 7,
    KIZUKI_KEY_LEFT = 8,
    KIZUKI_KEY_RIGHT = 9,
    KIZUKI_KEY_KANA = 10,
    KIZUKI_KEY_EISU = 11,
    KIZUKI_KEY_TAB = 12,
};

typedef uint32_t KizukiModifiers;
enum {
    KIZUKI_MODIFIER_CTRL = 1 << 0,
    KIZUKI_MODIFIER_ALT = 1 << 1,
    KIZUKI_MODIFIER_META = 1 << 2,
};

typedef struct {
    KizukiKey key;
    /* Unicode code point with Shift applied, for KIZUKI_KEY_CHAR only. */
    uint32_t character;
    KizukiModifiers modifiers;
    /*
     * Milliseconds from any fixed point. 0 for a key that must not count as pressed twice in a row,
     * such as one held down.
     */
    uint64_t time_ms;
} KizukiKeyEvent;

typedef uint32_t KizukiMode;
enum {
    KIZUKI_MODE_DIRECT = 0,
    KIZUKI_MODE_KANA = 1,
};

typedef uint32_t KizukiSegmentKind;
enum {
    KIZUKI_SEGMENT_CONVERTED = 0,
    KIZUKI_SEGMENT_COMPOSING = 1,
    KIZUKI_SEGMENT_ROMAJI = 2,
    /* Tells what the text after it is for. Not part of the input. */
    KIZUKI_SEGMENT_LABEL = 3,
};

typedef struct {
    KizukiStr text;
    KizukiSegmentKind kind;
} KizukiSegment;

typedef struct {
    KizukiStr text;
    /* Code point of the key that selects this candidate. */
    uint32_t key;
} KizukiCandidate;

typedef struct {
    /* When false, insert `commit` and then let the application handle the key. */
    bool consumed;
    /* When true, call kizuki_engine_supply_text right away. */
    bool needs_text;
    KizukiMode mode;
    /*
     * Text that `commit` and `preedit` take the place of: the selection if there is one, or else what
     * is right before the text being composed. Empty when nothing is replaced.
     */
    KizukiStr replaces;
    KizukiStr commit;
    const KizukiSegment *preedit;
    size_t preedit_len;
    /* The current page. Empty while the candidate list is closed. */
    const KizukiCandidate *candidates;
    size_t candidates_len;
    /* Index of the selected candidate within the page and within all candidates. */
    size_t candidate_selected;
    size_t candidate_position;
    size_t candidate_total;
    /* A problem with the user dictionary, the history or the log. Empty when there is none. */
    KizukiStr error;
} KizukiOutput;

/* Returns NULL on failure and writes a NUL-terminated message to `error` if it is not NULL. */
KizukiDictionary *kizuki_dictionary_load(const char *path, char *error, size_t error_size);

/*
 * Keeps registered words in the file at `path`, which is created when needed. Without this they are
 * lost with the dictionary. Affects engines created afterwards. Returns false if `path` is not UTF-8.
 */
bool kizuki_dictionary_set_user_path(KizukiDictionary *dictionary, const char *path);

/* The same for how often words were used, which is saved in the background a few seconds after use. */
bool kizuki_dictionary_set_history_path(KizukiDictionary *dictionary, const char *path);

/*
 * Prepares to log what is typed and how it is converted, in the directory at `path`, for engines
 * created afterwards. Nothing is logged until kizuki_dictionary_set_logging turns it on.
 */
bool kizuki_dictionary_set_log_path(KizukiDictionary *dictionary, const char *path);

/* Applies to existing engines too. Has no effect before kizuki_dictionary_set_log_path. */
void kizuki_dictionary_set_logging(KizukiDictionary *dictionary, bool enabled);

/* Engines created from the dictionary stay valid. */
void kizuki_dictionary_free(KizukiDictionary *dictionary);

/* An engine must not be used from two threads at once. */
KizukiEngine *kizuki_engine_new(const KizukiDictionary *dictionary);
void kizuki_engine_free(KizukiEngine *engine);

/* The returned output belongs to the engine and is valid until the next call on it. */
const KizukiOutput *kizuki_engine_handle(KizukiEngine *engine, KizukiKeyEvent event);

/*
 * Answers `needs_text` with the selected text and what is right before it, or before what is being
 * composed when nothing is selected. Both are UTF-8, and empty if the application does not tell.
 */
const KizukiOutput *kizuki_engine_supply_text(KizukiEngine *engine, KizukiStr selected,
                                              KizukiStr before);

/*
 * Commits whatever is being composed, for when input ends without a key such as on focus loss.
 * Text being converted again is put back as it was.
 */
const KizukiOutput *kizuki_engine_commit(KizukiEngine *engine);

/* Stops relating the next word to the last one, for when the cursor may have moved without a key. */
void kizuki_engine_forget_context(KizukiEngine *engine);

/* Switches the mode without a key press. What is being composed stays until the next key. */
const KizukiOutput *kizuki_engine_set_mode(KizukiEngine *engine, KizukiMode mode);

#ifdef __cplusplus
}
#endif

#endif
