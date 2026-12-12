/* Java(com.hsh.kovoicefix.NativeVoiceFix) ↔ Rust(ko_voice_fix) 다리.
 *
 * 글자는 모두 UTF-16 으로 넘긴다 — 한글·이모지가 깨지지 않는다.
 * Java byte[] 는 .kvf 모델 바이트를 그대로 넘긴다 (복사 한 번).
 */
#include <jni.h>
#include <stdint.h>
#include <string.h>
#include "ko_voice_fix.h"

static jstring string_from_u16(JNIEnv *env, uint16_t *out, int32_t out_len) {
    if (out == NULL) return NULL;
    jstring result = (*env)->NewString(env, (const jchar *) out, (jsize) out_len);
    kvf_free16(out, out_len);
    return result;
}

static const jchar *lock_string(JNIEnv *env, jstring s, jsize *n) {
    if (s == NULL) return NULL;
    *n = (*env)->GetStringLength(env, s);
    return (*env)->GetStringChars(env, s, NULL);
}

/* ── 교정 ─────────────────────────────────────────────────────────────── */

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_version(JNIEnv *env, jclass cls) {
    (void) env; (void) cls;
    return (jint) kvf_version();
}

JNIEXPORT jstring JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_fix(JNIEnv *env, jclass cls, jint tier, jstring text) {
    (void) cls;
    jsize n = 0;
    const jchar *in = lock_string(env, text, &n);
    if (in == NULL) return (*env)->NewStringUTF(env, "");
    int32_t out_len = 0;
    uint16_t *out = kvf_fix((int32_t) tier, (const uint16_t *) in, (int32_t) n, &out_len);
    (*env)->ReleaseStringChars(env, text, in);
    return string_from_u16(env, out, out_len);
}

JNIEXPORT jstring JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_fixInfo(JNIEnv *env, jclass cls, jint tier, jstring text) {
    (void) cls;
    jsize n = 0;
    const jchar *in = lock_string(env, text, &n);
    if (in == NULL) return (*env)->NewStringUTF(env, "");
    int32_t out_len = 0;
    uint16_t *out = kvf_fix_info((int32_t) tier, (const uint16_t *) in, (int32_t) n, &out_len);
    (*env)->ReleaseStringChars(env, text, in);
    return string_from_u16(env, out, out_len);
}

JNIEXPORT jstring JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_fixCustom(JNIEnv *env, jclass cls, jint handle, jstring text) {
    (void) cls;
    jsize n = 0;
    const jchar *in = lock_string(env, text, &n);
    if (in == NULL) return (*env)->NewStringUTF(env, "");
    int32_t out_len = 0;
    uint16_t *out = kvf_fix_custom((int32_t) handle, (const uint16_t *) in, (int32_t) n, &out_len);
    (*env)->ReleaseStringChars(env, text, in);
    return string_from_u16(env, out, out_len);
}

/* ── 모델 정보·불러오기 ──────────────────────────────────────────────── */

JNIEXPORT jstring JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_modelInfo(JNIEnv *env, jclass cls, jint tier) {
    (void) cls;
    int32_t out_len = 0;
    uint16_t *out = kvf_model_info((int32_t) tier, &out_len);
    return string_from_u16(env, out, out_len);
}

JNIEXPORT jstring JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_customInfo(JNIEnv *env, jclass cls, jint handle) {
    (void) cls;
    int32_t out_len = 0;
    uint16_t *out = kvf_custom_info((int32_t) handle, &out_len);
    return string_from_u16(env, out, out_len);
}

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_loadModel(JNIEnv *env, jclass cls, jbyteArray data) {
    (void) cls;
    if (data == NULL) return 0;
    jsize len = (*env)->GetArrayLength(env, data);
    jbyte *buf = (*env)->GetByteArrayElements(env, data, NULL);
    if (buf == NULL) return 0;
    int32_t handle = kvf_custom_load((const uint8_t *) buf, (int32_t) len);
    (*env)->ReleaseByteArrayElements(env, data, buf, JNI_ABORT);
    return (jint) handle;
}

JNIEXPORT jboolean JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_freeModel(JNIEnv *env, jclass cls, jint handle) {
    (void) env; (void) cls;
    return kvf_custom_free((int32_t) handle) ? JNI_TRUE : JNI_FALSE;
}

/* ── 자가학습 ────────────────────────────────────────────────────────── */

JNIEXPORT jboolean JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_learn(JNIEnv *env, jclass cls, jstring wrong, jstring right) {
    (void) cls;
    jsize wn = 0, rn = 0;
    const jchar *w = lock_string(env, wrong, &wn);
    const jchar *r = lock_string(env, right, &rn);
    jboolean ok = JNI_FALSE;
    if (w != NULL && r != NULL) {
        ok = kvf_learn((const uint16_t *) w, (int32_t) wn, (const uint16_t *) r, (int32_t) rn)
                 ? JNI_TRUE : JNI_FALSE;
    }
    if (w != NULL) (*env)->ReleaseStringChars(env, wrong, w);
    if (r != NULL) (*env)->ReleaseStringChars(env, right, r);
    return ok;
}

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_learnRevision(JNIEnv *env, jclass cls, jstring raw, jstring edited) {
    (void) cls;
    jsize an = 0, bn = 0;
    const jchar *a = lock_string(env, raw, &an);
    const jchar *b = lock_string(env, edited, &bn);
    jint learned = 0;
    if (a != NULL && b != NULL) {
        learned = kvf_learn_revision((const uint16_t *) a, (int32_t) an, (const uint16_t *) b, (int32_t) bn);
    }
    if (a != NULL) (*env)->ReleaseStringChars(env, raw, a);
    if (b != NULL) (*env)->ReleaseStringChars(env, edited, b);
    return learned;
}

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_learnRevisionAgainst(JNIEnv *env, jclass cls, jstring raw, jstring fixed, jstring edited) {
    (void) cls;
    jsize an = 0, fn = 0, bn = 0;
    const jchar *a = lock_string(env, raw, &an);
    const jchar *f = lock_string(env, fixed, &fn);
    const jchar *b = lock_string(env, edited, &bn);
    jint learned = 0;
    if (a != NULL && f != NULL && b != NULL) {
        learned = kvf_learn_revision_fixed((const uint16_t *) a, (int32_t) an,
                                           (const uint16_t *) f, (int32_t) fn,
                                           (const uint16_t *) b, (int32_t) bn);
    }
    if (a != NULL) (*env)->ReleaseStringChars(env, raw, a);
    if (f != NULL) (*env)->ReleaseStringChars(env, fixed, f);
    if (b != NULL) (*env)->ReleaseStringChars(env, edited, b);
    return learned;
}

JNIEXPORT jboolean JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_keepWord(JNIEnv *env, jclass cls, jstring word) {
    (void) cls;
    jsize n = 0;
    const jchar *w = lock_string(env, word, &n);
    jboolean ok = JNI_FALSE;
    if (w != NULL) {
        ok = kvf_learn_keep((const uint16_t *) w, (int32_t) n) ? JNI_TRUE : JNI_FALSE;
        (*env)->ReleaseStringChars(env, word, w);
    }
    return ok;
}

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_learnCount(JNIEnv *env, jclass cls) {
    (void) env; (void) cls;
    return kvf_learn_count();
}

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_learnClear(JNIEnv *env, jclass cls) {
    (void) env; (void) cls;
    return kvf_learn_clear();
}

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_learnSave(JNIEnv *env, jclass cls, jstring path) {
    (void) cls;
    jsize n = 0;
    const jchar *p = lock_string(env, path, &n);
    jint r = -1;
    if (p != NULL) {
        r = kvf_learn_save_path((const uint16_t *) p, (int32_t) n);
        (*env)->ReleaseStringChars(env, path, p);
    }
    return r;
}

JNIEXPORT jint JNICALL
Java_com_hsh_kovoicefix_NativeVoiceFix_learnLoad(JNIEnv *env, jclass cls, jstring path) {
    (void) cls;
    jsize n = 0;
    const jchar *p = lock_string(env, path, &n);
    jint r = -1;
    if (p != NULL) {
        r = kvf_learn_load_path((const uint16_t *) p, (int32_t) n);
        (*env)->ReleaseStringChars(env, path, p);
    }
    return r;
}
