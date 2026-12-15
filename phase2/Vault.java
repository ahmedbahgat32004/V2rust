package com.v2rust.client;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * The one key the app keeps for its own storage. It is generated inside the Android
 * keystore, so it never exists as bytes the app or a backup could read: the server
 * list on disk is ciphertext, and only this device can open it.
 *
 * What this does not cover: a rooted device, or code running inside this process, can
 * still ask the keystore to decrypt while the app is running. The key is lost if the
 * app's keystore entry is cleared (uninstall, factory reset, or a restored backup),
 * and the stored servers go with it.
 */
public final class Vault {

    private static final String ALIAS = "v2rust-store";
    private static final String TRANSFORMATION = "AES/GCM/NoPadding";
    private static final int NONCE = 12;
    private static final int TAG_BITS = 128;

    private Vault() {
    }

    private static SecretKey key() throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (!store.containsAlias(ALIAS)) {
            KeyGenerator generator =
                KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
            generator.init(new KeyGenParameterSpec.Builder(ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
            generator.generateKey();
        }
        return (SecretKey) store.getKey(ALIAS, null);
    }

    /** The nonce followed by the ciphertext, as base64, or null if it cannot be sealed. */
    public static String seal(String plain) {
        try {
            Cipher cipher = Cipher.getInstance(TRANSFORMATION);
            cipher.init(Cipher.ENCRYPT_MODE, key());
            byte[] nonce = cipher.getIV();
            byte[] body = cipher.doFinal(plain.getBytes("UTF-8"));
            byte[] out = new byte[nonce.length + body.length];
            System.arraycopy(nonce, 0, out, 0, nonce.length);
            System.arraycopy(body, 0, out, nonce.length, body.length);
            return Base64.encodeToString(out, Base64.NO_WRAP);
        } catch (Exception ex) {
            return null;
        }
    }

    /** The plaintext, or null when this device did not write it. */
    public static String open(String sealed) {
        try {
            byte[] all = Base64.decode(sealed, Base64.NO_WRAP);
            if (all.length <= NONCE) return null;
            Cipher cipher = Cipher.getInstance(TRANSFORMATION);
            cipher.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(TAG_BITS, all, 0, NONCE));
            return new String(cipher.doFinal(all, NONCE, all.length - NONCE), "UTF-8");
        } catch (Exception ex) {
            return null;
        }
    }
}
