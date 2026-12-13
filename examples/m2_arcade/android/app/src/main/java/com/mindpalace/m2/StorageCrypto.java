package com.mindpalace.m2;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import android.util.AtomicFile;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.util.Arrays;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Encrypted key/value storage backed by the AndroidKeyStore.
 *
 * <p>The AES-256-GCM key never leaves the keystore. Each value is a file in
 * {@code files/secure/}: {@code [0x01][12-byte IV][ciphertext + 16-byte tag]}.
 * Files are written through {@link AtomicFile}, so a crash cannot leave a
 * half-written value. {@code androidx.security:security-crypto} is deliberately
 * not used: this is the native keystore API with no extra dependency.
 *
 * <p>A write or delete replaces the file, so a corrupted value is recovered by
 * writing it again.
 */
final class StorageCrypto {
    private static final String KEYSTORE = "AndroidKeyStore";
    private static final String KEY_ALIAS = "com.mindpalace.m2.storage";
    private static final Object KEY_LOCK = new Object();
    private static final int KEY_BITS = 256;
    private static final int IV_BYTES = 12;
    private static final int TAG_BITS = 128;
    private static final byte FORMAT_VERSION = 0x01;

    private final File directory;

    StorageCrypto(Context context) {
        this.directory = new File(context.getFilesDir(), "secure");
        if (!directory.exists() && !directory.mkdirs()) {
            android.util.Log.w("MindPalace", "could not create " + directory);
        }
    }

    /** Returns the decrypted value, or {@code null} when the key does not exist. */
    synchronized byte[] read(String key) throws GeneralSecurityException {
        File file = fileFor(key);
        if (!file.isFile()) {
            return null;
        }
        AtomicFile atomic = new AtomicFile(file);
        byte[] raw;
        try {
            raw = atomic.readFully();
        } catch (IOException error) {
            throw new GeneralSecurityException("read failed: " + error.getMessage(), error);
        }
        if (raw.length < 2 + IV_BYTES || raw[0] != FORMAT_VERSION) {
            throw new GeneralSecurityException("corrupted");
        }
        byte[] iv = Arrays.copyOfRange(raw, 1, 1 + IV_BYTES);
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE, secretKey(), new GCMParameterSpec(TAG_BITS, iv));
        try {
            return cipher.doFinal(raw, 1 + IV_BYTES, raw.length - 1 - IV_BYTES);
        } catch (GeneralSecurityException error) {
            throw new GeneralSecurityException("corrupted", error);
        }
    }

    /** Encrypts and replaces the value for {@code key}. */
    synchronized void write(String key, byte[] value) throws GeneralSecurityException {
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        // The key is generated with randomized encryption required, so KeyMint
        // rejects a caller-provided IV ("Caller-provided IV not permitted").
        // Let the cipher/HAL generate the IV and persist cipher.getIV() below;
        // decryption still passes the stored IV explicitly, which is allowed.
        cipher.init(Cipher.ENCRYPT_MODE, secretKey());
        byte[] iv = cipher.getIV();
        if (iv == null || iv.length != IV_BYTES) {
            throw new GeneralSecurityException(
                    "cipher did not provide a " + IV_BYTES + "-byte IV");
        }
        byte[] ciphertext = cipher.doFinal(value);
        byte[] out = new byte[1 + IV_BYTES + ciphertext.length];
        out[0] = FORMAT_VERSION;
        System.arraycopy(iv, 0, out, 1, IV_BYTES);
        System.arraycopy(ciphertext, 0, out, 1 + IV_BYTES, ciphertext.length);

        AtomicFile atomic = new AtomicFile(fileFor(key));
        FileOutputStream stream = null;
        try {
            stream = atomic.startWrite();
            stream.write(out);
            stream.flush();
            stream.getFD().sync();
            atomic.finishWrite(stream);
        } catch (IOException error) {
            if (stream != null) {
                atomic.failWrite(stream);
            }
            throw new GeneralSecurityException("write failed: " + error.getMessage(), error);
        }
    }

    /** Deletes the value; missing keys are not an error. */
    synchronized void delete(String key) {
        AtomicFile atomic = new AtomicFile(fileFor(key));
        atomic.delete();
    }

    /** Lists every stored key name, decoded from its base64 filename. */
    synchronized String[] list() {
        String[] names = directory.list();
        if (names == null) {
            return new String[0];
        }
        String[] keys = new String[names.length];
        int count = 0;
        for (String name : names) {
            if (!name.endsWith(".bin")) {
                android.util.Log.w("MindPalace", "storage list: skipping " + name);
                continue;
            }
            String stem = name.substring(0, name.length() - 4);
            try {
                byte[] decoded = Base64.decode(stem,
                        Base64.URL_SAFE | Base64.NO_WRAP | Base64.NO_PADDING);
                keys[count++] = new String(decoded, StandardCharsets.UTF_8);
            } catch (IllegalArgumentException error) {
                android.util.Log.w("MindPalace", "storage list: undecodable " + name);
            }
        }
        return Arrays.copyOf(keys, count);
    }

    private File fileFor(String key) {
        String encoded = Base64.encodeToString(key.getBytes(StandardCharsets.UTF_8),
                Base64.URL_SAFE | Base64.NO_WRAP | Base64.NO_PADDING);
        return new File(directory, encoded + ".bin");
    }

    private SecretKey secretKey() throws GeneralSecurityException {
        synchronized (KEY_LOCK) {
            KeyStore store = KeyStore.getInstance(KEYSTORE);
            try {
                store.load(null);
                if (store.containsAlias(KEY_ALIAS)) {
                    return (SecretKey) store.getKey(KEY_ALIAS, null);
                }
            } catch (IOException error) {
                throw new GeneralSecurityException("keystore load failed", error);
            }
            KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE);
            generator.init(new KeyGenParameterSpec.Builder(
                    KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(KEY_BITS)
                    .setRandomizedEncryptionRequired(true)
                    .build());
            return generator.generateKey();
        }
    }

    /** Small JSON helpers shared with {@link EngineShim}. */
    static String jsonError(String key) {
        JSONObject json = new JSONObject();
        try {
            json.put("key", key);
            json.put("error", "corrupted");
        } catch (JSONException ignored) {
            return "{\"error\":\"corrupted\"}";
        }
        return json.toString();
    }
}
