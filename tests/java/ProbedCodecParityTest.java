import org.lunaris.dolby.info.Ac4Probe;
import org.lunaris.dolby.info.Ac4ProbeNative;

/**
 * 2H-7-10c-5a：probedCodec 的 Java 原实现与 Rust Native 实现逐输入对拍。
 * 同一输入（含 null、大小写、.secure 尾巴、Unicode）两实现必须同值。
 */
public class ProbedCodecParityTest {
    private static int bad = 0;
    private static int total = 0;

    private static void check(String input) {
        total++;
        boolean j = Ac4Probe.probedCodec(input);
        boolean n = Ac4ProbeNative.probedCodec(input);
        if (j != n) {
            System.out.println("MISMATCH input=[" + input + "] java=" + j + " native=" + n);
            bad++;
        }
    }

    public static void main(String[] args) {
        // null：Java 权威（Ac4Probe.java:47）显式 null → false
        check(null);
        // 精确命中（大小写不敏感）
        check("c2.dolby.ac4.decoder");
        check("C2.DOLBY.AC4.DECODER");
        check("OMX.dolby.ac4.decoder");
        check("omx.dolby.ac4.decoder");
        // .secure 尾巴（大小写混合）
        check("c2.dolby.ac4.decoder.Secure");
        check("OMX.DOLBY.AC4.DECODER.secure");
        // 非命中：别的解码器、前缀/后缀变体、空白
        check("c2.dolby.eac3.decoder");
        check("c2.dolby.ac4.decoder.foo");
        check("xc2.dolby.ac4.decoder");
        check("c2.dolby.ac4.decoderx");
        check("");
        check("   ");
        check("c2.android.ac4.decoder");
        // Unicode（2H-7-7c 属性测试已背书 Locale.ROOT 小写语义，这里端到端复验）
        check("C2.DOLBY.AC4.DECODER\u0130");
        check("\u00DF.dolby.ac4.decoder");
        check("c2.dolby.ac4.decodér");
        // 无状态幂等复验
        check("c2.dolby.ac4.decoder");
        if (bad != 0) {
            System.out.println("ProbedCodecParityTest FAIL: " + bad + "/" + total + " mismatches");
            System.exit(1);
        }
        System.out.println("ProbedCodecParityTest OK: " + total + " cases parity");
    }
}
