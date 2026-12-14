// SPDX-License-Identifier: GPL-3.0-only
package cn.jingproxy.remote;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.nio.charset.StandardCharsets;
import javax.net.ssl.SSLException;

public final class TransportProbe {
    public static void main(String[] args) throws Exception {
        String token = new String(Files.readAllBytes(Paths.get(args[1])), StandardCharsets.US_ASCII).trim();
        if (args[2].equals("-")) args[2] = "";
        try {
            String result = new RemoteClient(args[0], token, args[2]).request(args[3], args.length == 5 ? args[4] : null);
            System.out.println(result);
        } catch (RemoteClient.RequestError ex) {
            System.out.println(ex.status);
            System.exit(5);
        } catch (SSLException ex) {
            System.out.println("TLS_VALIDATION_FAILED");
            System.exit(6);
        }
    }
}
