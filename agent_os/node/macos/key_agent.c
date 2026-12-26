// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

// Minimal macOS key agent for traceweave-node. It holds the classical half of a composite
// signing key. Security.framework creates that half with kSecAttrIsExtractable=false, so it never
// leaves the Keychain; this process only signs by application tag. It is NOT a Secure Enclave
// key: creating one from an unsigned CLI fails with errSecMissingEntitlement.
//
//   traceweave-key-agent create|public|sign|delete TAG
//
// `sign` reads the message from standard input, never from an argument. Every answer is one line,
// "twka2 " and hexadecimal: an uncompressed point (create, public), a DER signature (sign) or
// nothing (delete). Exit codes: 0 done, 1 error, 2 usage, 3 no such key, 4 key exists already.
// TRACEWEAVE_KEYCHAIN names a keychain file to use instead of the default one.

#include <CoreFoundation/CoreFoundation.h>
#include <Security/Security.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// The node signs a short representative. This only bounds a mistake.
#define MAX_MESSAGE (64 * 1024)

enum { DONE = 0, FAILED = 1, USAGE = 2, NO_SUCH_KEY = 3, KEY_EXISTS = 4 };

static SecKeychainRef keychain = NULL;

static int fail(const char *what, OSStatus status) {
    fprintf(stderr, "%s failed (OSStatus %d)\n", what, (int)status);
    return FAILED;
}

static CFMutableDictionaryRef dictionary(void) {
    return CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
}

static CFMutableDictionaryRef query_for(CFDataRef tag) {
    CFMutableDictionaryRef query = dictionary();
    CFDictionarySetValue(query, kSecClass, kSecClassKey);
    CFDictionarySetValue(query, kSecAttrApplicationTag, tag);
    CFDictionarySetValue(query, kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom);
    if (keychain) {
        const void *only[] = {keychain};
        CFArrayRef list = CFArrayCreate(NULL, only, 1, &kCFTypeArrayCallBacks);
        CFDictionarySetValue(query, kSecMatchSearchList, list);
        CFRelease(list);
    }
    return query;
}

static OSStatus find_key(CFDataRef tag, SecKeyRef *key) {
    CFMutableDictionaryRef query = query_for(tag);
    CFDictionarySetValue(query, kSecAttrKeyClass, kSecAttrKeyClassPrivate);
    CFDictionarySetValue(query, kSecReturnRef, kCFBooleanTrue);
    OSStatus status = SecItemCopyMatching(query, (CFTypeRef *)key);
    CFRelease(query);
    return status;
}

static int answer(CFDataRef data) {
    printf("twka2 ");
    for (CFIndex index = 0; data && index < CFDataGetLength(data); index++) {
        printf("%02x", CFDataGetBytePtr(data)[index]);
    }
    printf("\n");
    return fflush(stdout) == 0 ? DONE : FAILED;
}

static int answer_public(SecKeyRef key) {
    SecKeyRef public_key = SecKeyCopyPublicKey(key);
    CFDataRef point = public_key ? SecKeyCopyExternalRepresentation(public_key, NULL) : NULL;
    if (!point || CFDataGetLength(point) != 65) return fail("reading the public key", errSecInvalidKeyRef);
    return answer(point);
}

static int create_key(CFDataRef tag) {
    CFMutableDictionaryRef private_attributes = dictionary();
    CFDictionarySetValue(private_attributes, kSecAttrIsPermanent, kCFBooleanTrue);
    CFDictionarySetValue(private_attributes, kSecAttrIsExtractable, kCFBooleanFalse);
    CFDictionarySetValue(private_attributes, kSecAttrApplicationTag, tag);
    CFMutableDictionaryRef attributes = dictionary();
    int bits = 256;
    CFNumberRef size = CFNumberCreate(NULL, kCFNumberIntType, &bits);
    CFDictionarySetValue(attributes, kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom);
    CFDictionarySetValue(attributes, kSecAttrKeySizeInBits, size);
    CFDictionarySetValue(attributes, kSecPrivateKeyAttrs, private_attributes);
    if (keychain) CFDictionarySetValue(attributes, kSecUseKeychain, keychain);
    CFErrorRef error = NULL;
    SecKeyRef key = SecKeyCreateRandomKey(attributes, &error);
    if (!key) return fail("creating the key", error ? (OSStatus)CFErrorGetCode(error) : errSecInternalError);
    return answer_public(key);
}

static int sign(SecKeyRef key) {
    static unsigned char message[MAX_MESSAGE + 1];
    size_t length = fread(message, 1, sizeof message, stdin);
    if (ferror(stdin) || length == 0 || length > MAX_MESSAGE) {
        fprintf(stderr, "sign needs a message of 1 to %d bytes on standard input\n", MAX_MESSAGE);
        return USAGE;
    }
    CFDataRef data = CFDataCreate(NULL, message, (CFIndex)length);
    CFErrorRef error = NULL;
    CFDataRef signature = SecKeyCreateSignature(key, kSecKeyAlgorithmECDSASignatureMessageX962SHA256, data, &error);
    if (!signature) return fail("signing", error ? (OSStatus)CFErrorGetCode(error) : errSecInternalError);
    return answer(signature);
}

int main(int argc, char **argv) {
    if (argc != 3 || argv[2][0] == '\0') {
        fprintf(stderr, "usage: traceweave-key-agent create|public|sign|delete TAG (sign reads standard input)\n");
        return USAGE;
    }
    const char *path = getenv("TRACEWEAVE_KEYCHAIN");
    if (path) {
        // A named keychain is for programs: never ask on the screen.
        SecKeychainSetUserInteractionAllowed(false);
        OSStatus status = SecKeychainOpen(path, &keychain);
        if (status != errSecSuccess) return fail("opening the keychain", status);
    }
    const char *command = argv[1];
    CFDataRef tag = CFDataCreate(NULL, (const UInt8 *)argv[2], (CFIndex)strlen(argv[2]));
    SecKeyRef key = NULL;
    OSStatus status = find_key(tag, &key);
    if (status != errSecSuccess && status != errSecItemNotFound) return fail("looking for the key", status);

    if (strcmp(command, "create") == 0) {
        if (!key) return create_key(tag);
        fprintf(stderr, "a key with this tag exists already\n");
        return KEY_EXISTS;
    }
    if (strcmp(command, "delete") == 0) {
        if (!key) return answer(NULL);
        CFMutableDictionaryRef query = query_for(tag);
        CFDictionarySetValue(query, kSecMatchLimit, kSecMatchLimitAll);
        status = SecItemDelete(query);
        return status == errSecSuccess ? answer(NULL) : fail("deleting the key", status);
    }
    if (strcmp(command, "public") != 0 && strcmp(command, "sign") != 0) {
        fprintf(stderr, "unknown command\n");
        return USAGE;
    }
    if (!key) {
        fprintf(stderr, "no key with this tag\n");
        return NO_SUCH_KEY;
    }
    return strcmp(command, "public") == 0 ? answer_public(key) : sign(key);
}
