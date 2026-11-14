// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: Apache-2.0
//
// Host-side Java reference for the TWPH3 layout (see docs/android_twph3_plan_2026-11-14.md).
// It is not part of CI: run it manually with BouncyCastle on the classpath to cross-check the
// Rust implementation before porting the same calls to the Android exporter.

import java.io.IOException;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.Security;
import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

import org.bouncycastle.asn1.ASN1Encodable;
import org.bouncycastle.asn1.ASN1Encoding;
import org.bouncycastle.asn1.ASN1Integer;
import org.bouncycastle.asn1.DERSequence;
import org.bouncycastle.asn1.x9.X9ECParameters;
import org.bouncycastle.crypto.digests.SHA256Digest;
import org.bouncycastle.crypto.signers.ECDSASigner;
import org.bouncycastle.crypto.signers.HMacDSAKCalculator;
import org.bouncycastle.crypto.generators.Argon2BytesGenerator;
import org.bouncycastle.crypto.params.Argon2Parameters;
import org.bouncycastle.crypto.params.ECDomainParameters;
import org.bouncycastle.crypto.params.ECPrivateKeyParameters;
import org.bouncycastle.crypto.params.ECPublicKeyParameters;
import org.bouncycastle.jce.provider.BouncyCastleProvider;
import org.bouncycastle.math.ec.ECPoint;
import org.bouncycastle.math.ec.custom.sec.SecP256R1Curve;

public final class Twph3Vector {
    private static final byte[] DOMAIN = "traceweave-portable-handoff-v1".getBytes(StandardCharsets.UTF_8);

    public static void main(String[] args) throws Exception {
        if (args.length != 3) {
            System.err.println("usage: Twph3Vector STATE_BIN OUT_TWPH3 PASSPHRASE");
            System.exit(2);
        }
        Security.addProvider(new BouncyCastleProvider());
        byte[] state = Files.readAllBytes(Path.of(args[0]));
        String passphrase = args[2];
        long signedAt = 4_000L;
        byte[] seed = new byte[32];
        java.util.Arrays.fill(seed, (byte) 9);

        X9ECParameters params = org.bouncycastle.asn1.x9.ECNamedCurveTable.getByName("secp256r1");
        ECDomainParameters domain = new ECDomainParameters(params.getCurve(), params.getG(), params.getN(), params.getH());
        ECPrivateKeyParameters priv = new ECPrivateKeyParameters(new BigInteger(1, seed), domain);
        ECPoint q = domain.getG().multiply(new BigInteger(1, seed)).normalize();
        ECPublicKeyParameters pub = new ECPublicKeyParameters(q, domain);
        byte[] spki = namedP256Spki(q);

        byte[] message = concat(DOMAIN, longBytes(signedAt), state);
        SHA256Digest digest = new SHA256Digest();
        digest.update(message, 0, message.length);
        byte[] hash = new byte[digest.getDigestSize()];
        digest.doFinal(hash, 0);
        ECDSASigner signer = new ECDSASigner(new HMacDSAKCalculator(new SHA256Digest()));
        signer.init(true, priv);
        BigInteger[] parts = signer.generateSignature(hash);
        byte[] sig = new DERSequence(new ASN1Encodable[] {
                new ASN1Integer(parts[0]), new ASN1Integer(parts[1])
        }).getEncoded(ASN1Encoding.DER);

        byte[] salt = new byte[16];
        java.util.Arrays.fill(salt, (byte) 7);
        byte[] nonce = new byte[12];
        java.util.Arrays.fill(nonce, (byte) 9);

        byte[] header = ByteBuffer.allocate(5 + 8 + 4 + spki.length + 4 + sig.length + 2 + salt.length + 2 + nonce.length)
                .put("TWPH3".getBytes(StandardCharsets.US_ASCII))
                .putLong(signedAt)
                .putInt(spki.length)
                .put(spki)
                .putInt(sig.length)
                .put(sig)
                .putShort((short) salt.length)
                .put(salt)
                .putShort((short) nonce.length)
                .put(nonce)
                .array();

        Argon2Parameters argonParams = new Argon2Parameters.Builder(Argon2Parameters.ARGON2_id)
                .withVersion(Argon2Parameters.ARGON2_VERSION_13)
                .withIterations(2)
                .withMemoryAsKB(19_456)
                .withParallelism(1)
                .withSalt(salt)
                .build();
        Argon2BytesGenerator generator = new Argon2BytesGenerator();
        generator.init(argonParams);
        byte[] key = new byte[32];
        generator.generateBytes(passphrase.getBytes(StandardCharsets.UTF_8), key);

        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding", "BC");
        cipher.init(Cipher.ENCRYPT_MODE, new SecretKeySpec(key, "AES"), new GCMParameterSpec(128, nonce));
        cipher.updateAAD(header);
        byte[] ciphertext = cipher.doFinal(state);

        byte[] envelope = ByteBuffer.allocate(header.length + 4 + ciphertext.length)
                .put(header)
                .putInt(ciphertext.length)
                .put(ciphertext)
                .array();
        Files.write(Path.of(args[1]), envelope);
        System.out.println(hex(spki));
    }

    // Named-curve SPKI (secp256r1), byte-identical to the Rust p256 encoder. SubjectPublicKeyInfoFactory
    // would emit explicit parameters here, which the host does not expect.
    private static byte[] namedP256Spki(ECPoint point) {
        byte[] prefix = hexToBytes("3059301306072a8648ce3d020106082a8648ce3d030107034200");
        byte[] x = fixed(point.getAffineXCoord().toBigInteger(), 32);
        byte[] y = fixed(point.getAffineYCoord().toBigInteger(), 32);
        return concat(prefix, new byte[] {0x04}, x, y);
    }

    private static byte[] fixed(BigInteger value, int length) {
        byte[] raw = value.toByteArray();
        byte[] out = new byte[length];
        int copy = Math.min(raw.length, length);
        System.arraycopy(raw, raw.length - copy, out, length - copy, copy);
        return out;
    }

    private static byte[] hexToBytes(String text) {
        byte[] out = new byte[text.length() / 2];
        for (int i = 0; i < out.length; i++) {
            out[i] = (byte) Integer.parseInt(text.substring(i * 2, i * 2 + 2), 16);
        }
        return out;
    }

    private static byte[] concat(byte[]... parts) {
        int length = 0;
        for (byte[] part : parts) {
            length += part.length;
        }
        ByteBuffer buffer = ByteBuffer.allocate(length);
        for (byte[] part : parts) {
            buffer.put(part);
        }
        return buffer.array();
    }

    private static byte[] longBytes(long value) {
        return ByteBuffer.allocate(8).putLong(value).array();
    }

    private static String hex(byte[] bytes) {
        StringBuilder builder = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) {
            builder.append(String.format("%02x", b));
        }
        return builder.toString();
    }
}
