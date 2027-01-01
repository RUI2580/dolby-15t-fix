import java.io.BufferedReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import org.lunaris.dolby.info.AudioFormatNative;

/**
 * 2H-7-10c-5b：resolveFull 对拍——数据源 info_format_golden.tsv 的全部 resolve 行
 * （即 Java PlaybackFormat.resolve 的黄金输出），Rust resolveFull 结果逐字符严格比对。
 */
public final class ResolveFullParityTest {
    private static byte[] fromHex(String v) {
        byte[] b = new byte[v.length() / 2];
        for (int i = 0; i < b.length; i++) {
            b[i] = (byte) Integer.parseInt(v.substring(i * 2, i * 2 + 2), 16);
        }
        return b;
    }

    private static String[] decList(String encListCol) {
        if (encListCol.equals("-")) {
            return null;
        }
        String joined = new String(fromHex(encListCol), StandardCharsets.UTF_8);
        return joined.split("\u0001", -1);
    }

    public static void main(String[] args) throws Exception {
        String tsv = System.getProperty("golden.tsv",
                "crates/dolby_app/tests/data/info_format_golden.tsv");
        List<String[]> rows = new ArrayList<>();
        try (BufferedReader r = Files.newBufferedReader(Paths.get(tsv), StandardCharsets.UTF_8)) {
            String line;
            while ((line = r.readLine()) != null) {
                if (line.startsWith("resolve\t")) {
                    // resolve\tformat\tnamesEnc\tlocalEnc\textractedEnc\tpfEnc
                    String[] c = line.split("\t", -1);
                    if (c.length == 6) {
                        rows.add(c);
                    }
                }
            }
        }
        if (rows.size() < 100) {
            throw new IllegalStateException("resolve rows too few: " + rows.size());
        }

        int ok = 0;
        int coverLocal = 0;
        int coverExtracted = 0;
        int coverAc4 = 0;
        for (String[] c : rows) {
            int format = Integer.parseInt(c[1]);
            String[] names = decList(c[2]);
            // golden 的 local/extracted 列是 enc(D' 明文)（生成器 src() 外层 hex）；解回 D' 明文再传 JNI。
            String localEnc = c[3].equals("-") ? "-"
                    : new String(fromHex(c[3]), StandardCharsets.UTF_8);
            String extractedEnc = c[4].equals("-") ? "-"
                    : new String(fromHex(c[4]), StandardCharsets.UTF_8);
            // 期望：pfEnc = hex(kindEnc ␂ decEnc ␂ srcEnc ␂ inferred)，解出 4 段与 String[4] 逐字符比。
            String[] exp = new String(fromHex(c[5]), StandardCharsets.UTF_8).split("\u0002", -1);
            if (exp.length != 4) {
                throw new IllegalStateException("bad pf row: " + c[5]);
            }
            // 注意层级：golden 的 pf 列是 enc(kindEnc ␂ decEnc ␂ src(srcEnc 外层 hex) ␂ inferred)；
            // 而 JNI wire 的槽位 2 是 D' 明文（SourceCodec.fromNative 直接按 U+0002 切分），
            // 所以把期望的 src 槽位解掉一层外层 hex 再逐字符比。
            exp[2] = exp[2].equals("-") ? "-" : new String(fromHex(exp[2]), StandardCharsets.UTF_8);
            String[] got = AudioFormatNative.resolveFull(format, names, localEnc, extractedEnc);
            if (got == null || got.length != 4) {
                throw new IllegalStateException("resolveFull returned bad array for format=" + format);
            }
            if (!got[0].equals(exp[0]) || !got[1].equals(exp[1])
                    || !got[2].equals(exp[2]) || !got[3].equals(exp[3])) {
                throw new AssertionError("mismatch on row: format=" + format
                        + "\n  exp=[" + exp[0] + ", " + exp[1] + ", " + exp[2] + ", " + exp[3] + "]"
                        + "\n  got=[" + got[0] + ", " + got[1] + ", " + got[2] + ", " + got[3] + "]");
            }
            ok++;
            if (!localEnc.equals("-")) {
                coverLocal++;
            }
            if (!extractedEnc.equals("-")) {
                coverExtracted++;
            }
            if (!exp[0].equals("-")
                    && new String(fromHex(exp[0]), StandardCharsets.UTF_8).startsWith("AC4")) {
                coverAc4++;
            }
        }
        if (coverLocal < 50 || coverExtracted < 50 || coverAc4 < 50) {
            throw new AssertionError("coverage too thin: local=" + coverLocal
                    + " extracted=" + coverExtracted + " ac4=" + coverAc4);
        }
        System.out.println("ResolveFullParityTest OK: " + ok + " cases parity (local=" + coverLocal
                + ", extracted=" + coverExtracted + ", ac4=" + coverAc4 + ")");
    }

    private ResolveFullParityTest() {
    }
}
