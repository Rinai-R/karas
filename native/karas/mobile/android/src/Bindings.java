package cn.rinai.karas.mygo;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.io.IOException;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

import static java.nio.charset.StandardCharsets.UTF_8;

final class Bindings {
    private static final String ALIAS = "karas.bindings.v1";
    private final SharedPreferences prefs;

    Bindings(Context context) {
        prefs = context.getSharedPreferences(ALIAS, Context.MODE_PRIVATE);
    }

    private static SecretKey key() throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        SecretKey key = (SecretKey) store.getKey(ALIAS, null);
        if (key != null) return key;
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(ALIAS,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
        return generator.generateKey();
    }

    synchronized String get(String name) {
        if (name == null) return null;
        String entry = prefs.getString(name, null);
        if (entry == null) return null;
        try {
            byte[] data = Base64.decode(entry, Base64.NO_WRAP);
            if (data.length < 28) return null;
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, data, 0, 12));
            cipher.updateAAD(name.getBytes(UTF_8));
            return new String(cipher.doFinal(data, 12, data.length - 12), UTF_8);
        } catch (GeneralSecurityException | IOException | RuntimeException e) {
            return null;
        }
    }

    synchronized boolean put(String name, String value) {
        if (name == null || value == null) return false;
        try {
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, key());
            cipher.updateAAD(name.getBytes(UTF_8));
            byte[] iv = cipher.getIV();
            if (iv.length != 12) return false;
            byte[] clear = value.getBytes(UTF_8);
            byte[] data = new byte[iv.length + cipher.getOutputSize(clear.length)];
            System.arraycopy(iv, 0, data, 0, iv.length);
            cipher.doFinal(clear, 0, clear.length, data, iv.length);
            return prefs.edit().putString(name, Base64.encodeToString(data, Base64.NO_WRAP)).commit();
        } catch (GeneralSecurityException | IOException | RuntimeException e) {
            return false;
        }
    }

    synchronized boolean remove(String name) {
        return name != null && prefs.edit().remove(name).commit();
    }
}
