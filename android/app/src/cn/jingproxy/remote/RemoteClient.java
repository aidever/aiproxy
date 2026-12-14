// SPDX-License-Identifier: GPL-3.0-only
package cn.jingproxy.remote;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.cert.CertificateException;
import java.security.cert.X509Certificate;
import java.util.Locale;
import javax.net.ssl.HttpsURLConnection;
import javax.net.ssl.SSLContext;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;

final class RemoteClient {
    private final URI address;
    private final String token;
    private final SSLContext pinned;
    static final class RequestError extends IOException {
        final int status;
        final String response;
        RequestError(int status, String response) {
            super("HTTP " + status);
            this.status = status;
            this.response = response;
        }
    }
    RemoteClient(String endpoint, String secret, String pin) throws Exception {
        URI parsed = new URI(endpoint.trim());
        if (!"https".equals(parsed.getScheme()) || parsed.getHost() == null
                || parsed.getUserInfo() != null || parsed.getRawQuery() != null
                || parsed.getRawFragment() != null || !(parsed.getRawPath().isEmpty() || parsed.getRawPath().equals("/"))
                || parsed.getPort() == 0 || parsed.getPort() > 65535) {
            throw new IllegalArgumentException("请输入 HTTPS 管理地址，不带路径或账号。");
        }
        this.address = new URI("https", null, parsed.getHost().toLowerCase(Locale.ROOT),
                parsed.getPort(), null, null, null);
        this.token = secret.trim();
        if (!token.matches("[a-f0-9]{64}")) {
            throw new IllegalArgumentException("访问令牌应为 64 位小写十六进制。");
        }
        String fingerprint = pin.trim().toLowerCase(Locale.ROOT).replace(":", "").replace(" ", "");
        if (!fingerprint.isEmpty() && !fingerprint.matches("[a-f0-9]{64}")) {
            throw new IllegalArgumentException("证书 SHA-256 指纹应为 64 位十六进制。");
        }
        pinned = fingerprint.isEmpty() ? null : pinnedCert(fingerprint);
    }
    String hostLabel() { return address.getAuthority(); }
    private static SSLContext pinnedCert(String fingerprint) throws GeneralSecurityException {
        final byte[] expected = new byte[32];
        for (int i = 0; i < expected.length; i++) {
            expected[i] = (byte) Integer.parseInt(fingerprint.substring(i * 2, i * 2 + 2), 16);
        }
        SSLContext context = SSLContext.getInstance("TLS");
        context.init(null, new TrustManager[]{new X509TrustManager() {
            @Override public X509Certificate[] getAcceptedIssuers() { return new X509Certificate[0]; }
            @Override public void checkClientTrusted(X509Certificate[] chain, String auth)
                    throws CertificateException { throw new CertificateException("unexpected client certificate"); }
            @Override public void checkServerTrusted(X509Certificate[] chain, String auth)
                    throws CertificateException {
                if (chain == null || chain.length == 0) throw new CertificateException("missing certificate");
                chain[0].checkValidity();
                try {
                    byte[] actual = MessageDigest.getInstance("SHA-256").digest(chain[0].getEncoded());
                    if (!MessageDigest.isEqual(expected, actual)) throw new CertificateException("certificate pin mismatch");
                } catch (GeneralSecurityException ex) { throw new CertificateException(ex); }
            }
        }}, null);
        return context;
    }

    String request(String action, String json) throws IOException {
        if (!action.equals("status") && !action.equals("preview") && !action.equals("apply") && !action.equals("undo")) {
            throw new IllegalArgumentException("unsupported action");
        }
        URL location = address.resolve("/api/" + action).toURL();
        HttpsURLConnection connection = (HttpsURLConnection) location.openConnection(java.net.Proxy.NO_PROXY);
        connection.setInstanceFollowRedirects(false);
        if (pinned != null) connection.setSSLSocketFactory(pinned.getSocketFactory());
        // In pinned mode we still use the platform HTTPS hostname verifier.
        connection.setConnectTimeout(7_000);
        connection.setReadTimeout(34_000);
        connection.setUseCaches(false);
        connection.setRequestProperty("Authorization", "Bearer " + token);
        connection.setRequestProperty("Accept", "application/json");
        try {
            if (!action.equals("status")) {
                connection.setRequestMethod("POST");
                connection.setDoOutput(true);
                connection.setRequestProperty("Content-Type", "application/json; charset=utf-8");
                byte[] body = json.getBytes(StandardCharsets.UTF_8);
                connection.setFixedLengthStreamingMode(body.length);
                try (java.io.OutputStream out = connection.getOutputStream()) { out.write(body); }
            }
            int status = connection.getResponseCode();
            if (status >= 300 && status < 400) throw new IOException("redirect refused");
            String media = connection.getContentType();
            if (media == null || !media.toLowerCase(Locale.ROOT).startsWith("application/json")) {
                throw new IOException("expected JSON response");
            }
            InputStream in = status == 200 ? connection.getInputStream() : connection.getErrorStream();
            if (in == null) throw new RequestError(status, "{}");
            try (InputStream stream = in; ByteArrayOutputStream out = new ByteArrayOutputStream()) {
                byte[] buf = new byte[4096]; int n;
                while ((n = stream.read(buf)) != -1) {
                    if (out.size() + n > 32_768) throw new IOException("response too large");
                    out.write(buf, 0, n);
                }
                String reply = new String(out.toByteArray(), StandardCharsets.UTF_8);
                if (status != 200) throw new RequestError(status, reply);
                return reply;
            }
        } finally { connection.disconnect(); }
    }
}
