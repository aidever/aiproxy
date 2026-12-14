#include "bridge.h"
#include <jni.h>
#include <stdlib.h>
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
