#include "bridge.h"
#include <jni.h>
#include <stdlib.h>
#include <string.h>
#include "_cgo_export.h"

static JavaVM *vm;
static jclass service;
static jmethodID protect_id;

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *machine, void *reserved) {
    JNIEnv *env = NULL;
    if ((*machine)->GetEnv(machine, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    jclass local = (*env)->FindClass(env, "cn/jingproxy/vpn/JingVpnService");
    if (!local) return JNI_ERR;
    service = (*env)->NewGlobalRef(env, local);
    if (!service) return JNI_ERR;
    protect_id = (*env)->GetStaticMethodID(env, service, "protectOutbound", "(I)Z");
    if (!protect_id) return JNI_ERR;
    vm = machine;
    return JNI_VERSION_1_6;
}

int jing_protect(int fd) {
    JNIEnv *env = NULL;
    int detached = 0;
    jint status = (*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6);
    if (status == JNI_EDETACHED) {
        if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) return 0;
        detached = 1;
    } else if (status != JNI_OK) return 0;
    jboolean result = (*env)->CallStaticBooleanMethod(env, service, protect_id, (jint) fd);
    if ((*env)->ExceptionCheck(env)) { (*env)->ExceptionClear(env); result = JNI_FALSE; }
    if (detached) (*vm)->DetachCurrentThread(vm);
    return result == JNI_TRUE;
}

JNIEXPORT jint JNICALL Java_cn_jingproxy_vpn_JingVpnService_startEngine(JNIEnv *env, jclass cls, jint fd, jstring path, jbyteArray data) {
    const char *pathChars = (*env)->GetStringUTFChars(env, path, NULL);
    if (!pathChars) return 1;
    jbyte *dataChars = (*env)->GetByteArrayElements(env, data, NULL);
    if (!dataChars) { (*env)->ReleaseStringUTFChars(env, path, pathChars); return 1; }
    int result = jingStart(fd, (char *) pathChars, (char *) dataChars, (*env)->GetArrayLength(env, data));
    (*env)->ReleaseByteArrayElements(env, data, dataChars, JNI_ABORT);
    (*env)->ReleaseStringUTFChars(env, path, pathChars);
    return result;
}
JNIEXPORT void JNICALL Java_cn_jingproxy_vpn_JingVpnService_stopEngine(JNIEnv *env, jclass cls) { jingStop(); }

JNIEXPORT jbyteArray JNICALL Java_cn_jingproxy_vpn_JingVpnService_engineSnapshot(JNIEnv *env, jclass cls, jint kind) {
    char *result = jingSnapshot(kind);
    if (!result) return NULL;
    size_t n = strlen(result);
    jbyteArray value = (*env)->NewByteArray(env, (jsize) n);
    if (value) (*env)->SetByteArrayRegion(env, value, 0, (jsize) n, (const jbyte *) result);
    free(result);
    return value;
}

JNIEXPORT jint JNICALL Java_cn_jingproxy_vpn_JingVpnService_engineSelect(JNIEnv *env, jclass cls, jbyteArray data) {
    jbyte *value = (*env)->GetByteArrayElements(env, data, NULL);
    if (!value) return 1;
    jint result = jingSelect((char *) value, (*env)->GetArrayLength(env, data));
    (*env)->ReleaseByteArrayElements(env, data, value, JNI_ABORT);
    return result;
}

JNIEXPORT jint JNICALL Java_cn_jingproxy_vpn_JingVpnService_engineReplaceReviewedRules(JNIEnv *env, jclass cls, jbyteArray data) {
    jbyte *value = (*env)->GetByteArrayElements(env, data, NULL);
    if (!value) return 1;
    jint result = jingReplaceReviewedRules((char *) value, (*env)->GetArrayLength(env, data));
    (*env)->ReleaseByteArrayElements(env, data, value, JNI_ABORT);
    return result;
}
