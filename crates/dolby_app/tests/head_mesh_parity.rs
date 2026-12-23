use dolby_app::head_mesh::{
    HeadMesh, PROFILE, catmull_rom, create, gauss, lerp, sample_profile, smoothstep,
};
use std::fs;
use std::path::Path;

fn clean_f32(v: f32) -> u32 {
    if v.is_nan() { 0x7fc0_0000 } else { v.to_bits() }
}

fn fmt_f32(v: f32) -> String {
    format!("{:08x}", clean_f32(v))
}

fn parse_f32(s: &str) -> f32 {
    match s {
        "NaN" => f32::NAN,
        "+Inf" => f32::INFINITY,
        "-Inf" => f32::NEG_INFINITY,
        "-0.0" => -0.0,
        _ => s
            .parse::<f32>()
            .unwrap_or_else(|e| panic!("bad f32 '{}': {}", s, e)),
    }
}

fn fnv1a64(bytes: &[u8], reverse: bool) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for i in 0..bytes.len() {
        let idx = if reverse { bytes.len() - 1 - i } else { i };
        h ^= bytes[idx] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn arr_hash(bytes: &[u8]) -> String {
    format!(
        "{}|{:016x}|{:016x}",
        bytes.len(),
        fnv1a64(bytes, false),
        fnv1a64(bytes, true)
    )
}

fn f32_le_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&clean_f32(*x).to_le_bytes());
    }
    out
}

fn i32_le_bytes(v: &[i32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

fn hash_mesh(m: &HeadMesh) -> String {
    format!(
        "{}|{}|{}|{}",
        arr_hash(&f32_le_bytes(&m.pos)),
        arr_hash(&f32_le_bytes(&m.norm)),
        arr_hash(&m.mat.iter().map(|b| *b as u8).collect::<Vec<u8>>()),
        arr_hash(&i32_le_bytes(&m.tri)),
    )
}

fn slice_head5_f32(v: &[f32], last: bool) -> String {
    let s = if last { &v[v.len() - 5..] } else { &v[..5] };
    s.iter().map(|x| fmt_f32(*x)).collect::<Vec<_>>().join(",")
}

fn slice_head5_u8(v: &[i8], last: bool) -> String {
    let s = if last { &v[v.len() - 5..] } else { &v[..5] };
    s.iter()
        .map(|x| format!("{:02x}", *x as u8))
        .collect::<Vec<_>>()
        .join(",")
}

fn slice_head5_i32(v: &[i32], last: bool) -> String {
    let s = if last { &v[v.len() - 5..] } else { &v[..5] };
    s.iter()
        .map(|x| format!("{:08x}", x))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn head_mesh_golden_parity() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/head_mesh_golden.tsv");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing fixture {}: {}", path.display(), e));
    let mesh = create();
    let mut checked = 0usize;

    for (idx, raw) in text.lines().enumerate() {
        if raw.is_empty() {
            continue;
        }
        let line_no = idx + 1;
        let parts: Vec<&str> = raw.split('\t').collect();
        assert!(
            parts.len() >= 3,
            "fixture line {} bad columns: {}",
            line_no,
            raw
        );
        let method = parts[0];
        let args = parts[1];
        let expected = parts[2];
        let actual = match method {
            "counts" => format!("{}|{}", mesh.vertex_count, mesh.tri_count),
            "create_hash" => hash_mesh(&mesh),
            "pos_first5" => slice_head5_f32(&mesh.pos, false),
            "pos_last5" => slice_head5_f32(&mesh.pos, true),
            "norm_first5" => slice_head5_f32(&mesh.norm, false),
            "norm_last5" => slice_head5_f32(&mesh.norm, true),
            "mat_first5" => slice_head5_u8(&mesh.mat, false),
            "mat_last5" => slice_head5_u8(&mesh.mat, true),
            "tri_first5" => slice_head5_i32(&mesh.tri, false),
            "tri_last5" => slice_head5_i32(&mesh.tri, true),
            "sampleProfile" | "catmullRom" | "gauss" | "smoothstep" | "lerp" => {
                let xs: Vec<f32> = args.split(',').map(parse_f32).collect();
                match method {
                    "sampleProfile" => {
                        let r = sample_profile(xs[0]);
                        r.iter().map(|v| fmt_f32(*v)).collect::<Vec<_>>().join("|")
                    }
                    "catmullRom" => fmt_f32(catmull_rom(xs[0], xs[1], xs[2], xs[3], xs[4])),
                    "gauss" => fmt_f32(gauss(xs[0], xs[1], xs[2])),
                    "smoothstep" => fmt_f32(smoothstep(xs[0], xs[1], xs[2])),
                    "lerp" => fmt_f32(lerp(xs[0], xs[1], xs[2])),
                    _ => unreachable!(),
                }
            }
            _ => panic!("fixture line {} unknown method '{}'", line_no, method),
        };
        assert_eq!(
            actual, expected,
            "MISMATCH line {} method={} args='{}' expected='{}' actual='{}'",
            line_no, method, args, expected, actual
        );
        checked += 1;
    }
    assert!(checked >= 50, "fixture too small: {} lines", checked);
}

#[test]
fn profile_table_length_and_boundary_rows() {
    assert_eq!(PROFILE.len(), 21);
    assert_eq!(PROFILE[0].len(), 4);
    assert_eq!(PROFILE[0], [0.840, 0.020, 0.020, 0.000]);
    assert_eq!(PROFILE[20], [-1.080, 0.025, 0.025, 0.000]);
}

#[test]
fn create_mesh_has_expected_counts_and_trimmed_arrays() {
    let m = create();
    assert_eq!((m.vertex_count, m.tri_count), (4373, 7968));
    assert_eq!(m.pos.len(), m.vertex_count as usize * 3);
    assert_eq!(m.norm.len(), m.vertex_count as usize * 3);
    assert_eq!(m.mat.len(), m.vertex_count as usize);
    assert_eq!(m.tri.len(), m.tri_count as usize * 3);
}

#[test]
fn create_triangle_indices_within_vertex_range() {
    let m = create();
    assert!(
        m.tri
            .iter()
            .all(|&i| i >= 0 && (i as usize) < m.vertex_count as usize)
    );
}

#[test]
fn sample_profile_clamps_nan_and_out_of_range() {
    let zero = sample_profile(0.0);
    assert_eq!(sample_profile(-1.0), zero);
    assert_eq!(sample_profile(2.0), sample_profile(1.0));
    assert_eq!(sample_profile(f32::NAN).map(clean_f32), [0x7fc0_0000; 4]);
}

#[test]
fn gauss_zero_sigma_and_nan() {
    assert!(gauss(0.0, 0.0, 0.0).is_nan());
    assert!(gauss(f32::NAN, 0.0, 1.0).is_nan());
    assert_eq!(gauss(0.48, 0.48, 0.15).to_bits(), 1.0f32.to_bits());
}

#[test]
fn smoothstep_clamping_and_flat_range() {
    assert_eq!(smoothstep(0.0, 1.0, -2.0), 0.0);
    assert_eq!(smoothstep(0.0, 1.0, 2.0), 1.0);
    assert!(smoothstep(0.0, 1.0, f32::NAN).is_nan());
    assert!(smoothstep(1.0, 1.0, 1.0).is_nan());
}

#[test]
fn catmull_rom_and_lerp_signed_zero() {
    // Java 黄金 fixture：catmullRom(-0.0 × 5) -> 00000000
    assert_eq!(catmull_rom(-0.0, -0.0, -0.0, -0.0, -0.0).to_bits(), 0);
    assert_eq!(lerp(-0.0, 0.0, -0.0).to_bits(), (-0.0f32).to_bits());
}

#[test]
fn ulp_helper_reports_difference() {
    let a = 0.18326f32;
    let b = f32::from_bits(a.to_bits() + 1);
    assert_eq!(fmt_f32(a), "3e3ba882");
    assert_ne!(fmt_f32(a), fmt_f32(b));
}
