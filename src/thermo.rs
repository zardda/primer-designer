use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

const CACHE_MAX: usize = 300_000;

#[inline]
pub fn comp_byte(b: u8) -> u8 {
    match b {
        b'A' => b'T',
        b'T' => b'A',
        b'C' => b'G',
        b'G' => b'C',
        b'N' => b'N',
        b'a' => b't',
        b't' => b'a',
        b'c' => b'g',
        b'g' => b'c',
        b'n' => b'n',
        other => other,
    }
}

pub fn rc_bytes(seq: &[u8]) -> Vec<u8> {
    seq.iter().rev().map(|&b| comp_byte(b)).collect()
}

pub fn rc(seq: &str) -> String {
    let out = rc_bytes(seq.as_bytes());
    String::from_utf8(out).unwrap_or_else(|_| {
        seq.chars()
            .rev()
            .map(|c| match c {
                'A' => 'T',
                'T' => 'A',
                'C' => 'G',
                'G' => 'C',
                'N' => 'N',
                'a' => 't',
                't' => 'a',
                'c' => 'g',
                'g' => 'c',
                'n' => 'n',
                other => other,
            })
            .collect()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThermoBackend {
    Primer3,
    Pure,
}

impl ThermoBackend {
    pub fn model_name(&self) -> &'static str {
        match self {
            Self::Primer3 => "primer3",
            Self::Pure => "thermo",
        }
    }

    pub fn source_name(&self) -> &'static str {
        match self {
            Self::Primer3 => "libprimer3-native",
            Self::Pure => "pure-rust",
        }
    }

    pub fn version(&self) -> &'static str {
        match self {
            Self::Primer3 => "2.4.0",
            Self::Pure => "thermo.rs",
        }
    }
}

struct BoundedMap<K, V> {
    map: HashMap<K, V>,
    order: VecDeque<K>,
    cap: usize,
}

impl<K: Eq + std::hash::Hash + Clone, V: Copy> BoundedMap<K, V> {
    fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            cap,
        }
    }

    fn get(&self, k: &K) -> Option<V> {
        self.map.get(k).copied()
    }

    fn insert(&mut self, k: K, v: V) {
        if self.map.contains_key(&k) {
            self.map.insert(k, v);
            return;
        }
        if self.map.len() >= self.cap {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        self.order.push_back(k.clone());
        self.map.insert(k, v);
    }
}

struct ThermoCache {
    tm: BoundedMap<String, f64>,
    hp: BoundedMap<String, f64>,
    hd: BoundedMap<String, f64>,
    he: BoundedMap<(String, String), (f64, f64)>,
}

impl ThermoCache {
    fn new() -> Self {
        let quarter = CACHE_MAX / 4;
        Self {
            tm: BoundedMap::new(quarter),
            hp: BoundedMap::new(quarter),
            hd: BoundedMap::new(quarter),
            he: BoundedMap::new(quarter),
        }
    }
}

pub struct ThermoCalc {
    backend: ThermoBackend,
    cache: Mutex<ThermoCache>,
}

impl ThermoCalc {
    pub fn new(backend: ThermoBackend) -> Self {
        if backend == ThermoBackend::Primer3 {
            p3_ffi::ensure_init();
        }
        Self {
            backend,
            cache: Mutex::new(ThermoCache::new()),
        }
    }

    pub fn backend(&self) -> ThermoBackend {
        self.backend
    }

    pub fn tm(&self, seq: &str) -> f64 {
        {
            let guard = self.cache.lock().unwrap();
            if let Some(v) = guard.tm.get(&seq.to_string()) {
                return v;
            }
        }
        let v = match self.backend {
            ThermoBackend::Primer3 => p3_ffi::calc_tm(seq),
            ThermoBackend::Pure => pure_thermo::tm(seq, 50.0, 50e-9),
        };
        let mut guard = self.cache.lock().unwrap();
        guard.tm.insert(seq.to_string(), v);
        v
    }

    pub fn dhairpin(&self, seq: &str) -> f64 {
        {
            let guard = self.cache.lock().unwrap();
            if let Some(v) = guard.hp.get(&seq.to_string()) {
                return v;
            }
        }
        let v = match self.backend {
            ThermoBackend::Primer3 => p3_ffi::calc_hairpin(seq),
            ThermoBackend::Pure => pure_thermo::hairpin(seq, 50.0, 50e-9).0,
        };
        let mut guard = self.cache.lock().unwrap();
        guard.hp.insert(seq.to_string(), v);
        v
    }

    pub fn dhomodim(&self, seq: &str) -> f64 {
        {
            let guard = self.cache.lock().unwrap();
            if let Some(v) = guard.hd.get(&seq.to_string()) {
                return v;
            }
        }
        let v = match self.backend {
            ThermoBackend::Primer3 => p3_ffi::calc_homodimer(seq),
            ThermoBackend::Pure => pure_thermo::homodimer(seq, 50.0, 50e-9).0,
        };
        let mut guard = self.cache.lock().unwrap();
        guard.hd.insert(seq.to_string(), v);
        v
    }

    fn heterodimer_pair(&self, a: &str, b: &str) -> (f64, f64) {
        let (x, y) = if a <= b { (a, b) } else { (b, a) };
        let key = (x.to_string(), y.to_string());
        {
            let guard = self.cache.lock().unwrap();
            if let Some(v) = guard.he.get(&key) {
                return v;
            }
        }
        let v = match self.backend {
            ThermoBackend::Primer3 => p3_ffi::calc_heterodimer(x, y),
            ThermoBackend::Pure => pure_thermo::heterodimer(x, y, 50.0, 50e-9),
        };
        let mut guard = self.cache.lock().unwrap();
        guard.he.insert(key, v);
        v
    }

    pub fn dhetero(&self, a: &str, b: &str) -> f64 {
        self.heterodimer_pair(a, b).0
    }

    pub fn thetero(&self, a: &str, b: &str) -> f64 {
        self.heterodimer_pair(a, b).1
    }
}

// ============================================================================
// Native libprimer3 C FFI (statically linked from vendor/libprimer3)
// ============================================================================
mod p3_ffi {
    use std::ffi::{c_char, c_double, c_int, c_uchar, CString};
    use std::ptr;
    use std::sync::{Mutex, Once};

    #[repr(C)]
    struct TmRet {
        tm: c_double,
        bound: c_double,
    }

    #[repr(C)]
    struct ThalArgs {
        align_type: c_int,
        max_loop: c_int,
        mv: c_double,
        dv: c_double,
        dntp: c_double,
        dna_conc: c_double,
        temp: c_double,
        dimer: c_int,
    }

    #[repr(C)]
    struct ThalResults {
        msg: [c_char; 255],
        no_structure: c_int,
        temp: c_double,
        ds: c_double,
        dh: c_double,
        dg: c_double,
        align_end_1: c_int,
        align_end_2: c_int,
        sec_struct: *mut c_char,
    }

    #[repr(C)]
    struct ThalParameters {
        dangle_dh: *mut c_char,
        dangle_ds: *mut c_char,
        loops_dh: *mut c_char,
        loops_ds: *mut c_char,
        stack_dh: *mut c_char,
        stack_ds: *mut c_char,
        stackmm_dh: *mut c_char,
        stackmm_ds: *mut c_char,
        tetraloop_dh: *mut c_char,
        tetraloop_ds: *mut c_char,
        triloop_dh: *mut c_char,
        triloop_ds: *mut c_char,
        tstack_tm_inf_ds: *mut c_char,
        tstack_dh: *mut c_char,
        tstack2_dh: *mut c_char,
        tstack2_ds: *mut c_char,
    }

    impl ThalParameters {
        fn zeroed() -> Self {
            Self {
                dangle_dh: ptr::null_mut(),
                dangle_ds: ptr::null_mut(),
                loops_dh: ptr::null_mut(),
                loops_ds: ptr::null_mut(),
                stack_dh: ptr::null_mut(),
                stack_ds: ptr::null_mut(),
                stackmm_dh: ptr::null_mut(),
                stackmm_ds: ptr::null_mut(),
                tetraloop_dh: ptr::null_mut(),
                tetraloop_ds: ptr::null_mut(),
                triloop_dh: ptr::null_mut(),
                triloop_ds: ptr::null_mut(),
                tstack_tm_inf_ds: ptr::null_mut(),
                tstack_dh: ptr::null_mut(),
                tstack2_dh: ptr::null_mut(),
                tstack2_ds: ptr::null_mut(),
            }
        }
    }

    impl ThalResults {
        fn zeroed() -> Self {
            Self {
                msg: [0; 255],
                no_structure: 0,
                temp: 0.0,
                ds: 0.0,
                dh: 0.0,
                dg: 0.0,
                align_end_1: 0,
                align_end_2: 0,
                sec_struct: ptr::null_mut(),
            }
        }
    }

    extern "C" {
        fn seqtm(
            seq: *const c_char,
            dna_conc: c_double,
            salt_conc: c_double,
            divalent_conc: c_double,
            dntp_conc: c_double,
            dmso_conc: c_double,
            dmso_fact: c_double,
            formamide_conc: c_double,
            nn_max_len: c_int,
            tm_method: c_int,
            salt_corrections: c_int,
            annealing_temp: c_double,
        ) -> TmRet;

        fn thal_set_null_parameters(a: *mut ThalParameters) -> c_int;
        fn set_default_thal_parameters(a: *mut ThalParameters) -> c_int;
        fn get_thermodynamic_values(tp: *const ThalParameters, o: *mut ThalResults) -> c_int;
        fn thal_free_parameters(a: *mut ThalParameters) -> c_int;

        fn thal(
            oligo1: *const c_uchar,
            oligo2: *const c_uchar,
            a: *const ThalArgs,
            mode: c_int,
            o: *mut ThalResults,
            print_output: c_int,
        );
    }

    const THAL_ANY: c_int = 1;
    const THAL_HAIRPIN: c_int = 4;
    const THL_GENERAL: c_int = 1;

    static INIT: Once = Once::new();
    // thal.c uses static global DP buffers, so serialize all calls into thal().
    static THAL_LOCK: Mutex<()> = Mutex::new(());

    pub fn ensure_init() {
        INIT.call_once(|| unsafe {
            let mut params = ThalParameters::zeroed();
            let mut res = ThalResults::zeroed();
            thal_set_null_parameters(&mut params);
            if set_default_thal_parameters(&mut params) != 0 {
                panic!("libprimer3: set_default_thal_parameters failed");
            }
            let rc = get_thermodynamic_values(&params, &mut res);
            thal_free_parameters(&mut params);
            if rc != 0 {
                let msg = std::ffi::CStr::from_ptr(res.msg.as_ptr())
                    .to_string_lossy()
                    .into_owned();
                panic!("libprimer3: get_thermodynamic_values failed: {}", msg);
            }
        });
    }

    fn is_acgt_only(s: &str) -> bool {
        !s.is_empty()
            && s.bytes()
                .all(|b| matches!(b, b'A' | b'C' | b'G' | b'T' | b'a' | b'c' | b'g' | b't'))
    }

    pub fn calc_tm(seq: &str) -> f64 {
        if !is_acgt_only(seq) {
            return 0.0;
        }
        let up = seq.to_ascii_uppercase();
        let Ok(cstr) = CString::new(up) else {
            return 0.0;
        };
        let ret = unsafe {
            seqtm(
                cstr.as_ptr(),
                50.0,  // dna_conc (nM)
                50.0,  // mv_conc (mM)
                1.5,   // dv_conc (mM)
                0.6,   // dntp_conc (mM)
                0.0,   // dmso_conc (%)
                0.6,   // dmso_fact
                0.0,   // formamide_conc
                60,    // max_nn_length
                1,     // santalucia_auto
                1,     // santalucia salt correction
                -10.0, // default annealing_temp
            )
        };
        if ret.tm.is_finite() && ret.tm > -1000.0 {
            ret.tm
        } else {
            0.0
        }
    }

    fn run_thal(s1: &str, s2: &str, align_type: c_int, dimer: c_int) -> (f64, f64) {
        ensure_init();
        if s1.is_empty() || s2.is_empty() || s1.len() > 60 || s2.len() > 60 {
            return (0.0, 0.0);
        }
        let u1 = s1.to_ascii_uppercase();
        let u2 = s2.to_ascii_uppercase();
        let (Ok(c1), Ok(c2)) = (CString::new(u1), CString::new(u2)) else {
            return (0.0, 0.0);
        };
        let args = ThalArgs {
            align_type,
            max_loop: 30,
            mv: 50.0,
            dv: 1.5,
            dntp: 0.6,
            dna_conc: 50.0,
            temp: 37.0 + 273.15,
            dimer,
        };
        let mut res = ThalResults::zeroed();
        let _guard = THAL_LOCK.lock().unwrap();
        unsafe {
            thal(
                c1.as_ptr() as *const c_uchar,
                c2.as_ptr() as *const c_uchar,
                &args,
                THL_GENERAL,
                &mut res,
                0,
            );
        }
        if res.no_structure != 0 {
            return (0.0, 0.0);
        }
        let dg_kcal = if res.dg.is_finite() {
            res.dg / 1000.0
        } else {
            0.0
        };
        let temp = if res.temp.is_finite() {
            res.temp
        } else {
            0.0
        };
        (dg_kcal, temp)
    }

    pub fn calc_hairpin(seq: &str) -> f64 {
        run_thal(seq, seq, THAL_HAIRPIN, 0).0
    }

    pub fn calc_homodimer(seq: &str) -> f64 {
        run_thal(seq, seq, THAL_ANY, 1).0
    }

    pub fn calc_heterodimer(a: &str, b: &str) -> (f64, f64) {
        run_thal(a, b, THAL_ANY, 1)
    }
}

// ============================================================================
// Pure-Rust port of thermo.py (SantaLucia 1998, exact parity with Python)
// ============================================================================
pub mod pure_thermo {
    use super::rc_bytes;

    const INIT_DH_GC: f64 = 0.2;
    const INIT_DH_AT: f64 = 2.2;
    const INIT_DS_GC: f64 = -5.7;
    const INIT_DS_AT: f64 = 6.9;
    const R_GAS: f64 = 1.987;

    #[inline]
    fn base_idx(b: u8) -> Option<usize> {
        match b {
            b'A' => Some(0),
            b'C' => Some(1),
            b'G' => Some(2),
            b'T' => Some(3),
            _ => None,
        }
    }

    #[inline]
    fn nn_dh_ds(a: u8, b: u8) -> Option<(f64, f64)> {
        let idx = base_idx(a)? * 4 + base_idx(b)?;
        // Order: A=0, C=1, G=2, T=3
        const TABLE: [(f64, f64); 16] = [
            (-7.9, -22.2),  // AA
            (-8.4, -22.4),  // AC
            (-7.8, -21.0),  // AG
            (-7.2, -20.4),  // AT
            (-8.5, -22.7),  // CA
            (-8.0, -19.9),  // CC
            (-10.6, -27.2), // CG
            (-7.8, -21.0),  // CT
            (-8.2, -22.2),  // GA
            (-9.8, -24.4),  // GC
            (-8.0, -19.9),  // GG
            (-8.4, -22.4),  // GT
            (-7.2, -21.3),  // TA
            (-8.2, -22.2),  // TC
            (-8.5, -22.7),  // TG
            (-7.9, -22.2),  // TT
        ];
        Some(TABLE[idx])
    }

    #[inline]
    fn loop_pen(n: usize) -> f64 {
        match n {
            0..=2 => 99.0,
            3 => 3.4,
            4 => 2.8,
            5 => 2.3,
            6 => 2.0,
            7 => 1.8,
            8 => 1.7,
            9 => 1.6,
            10..=30 => 1.6 + 0.35 * ((n as f64) / 9.0).ln() + 0.02 * ((n - 9) as f64),
            _ => {
                1.6 + 0.35 * (30.0_f64 / 9.0).ln()
                    + 0.02 * 21.0
                    + 0.5 * ((n as f64) / 30.0).ln()
            }
        }
    }

    #[inline]
    fn salt_ds(n_pairs: usize, na_mm: f64) -> f64 {
        0.368 * ((n_pairs as f64) - 1.0) * (na_mm / 1000.0).ln()
    }

    fn stem_thermo(arm: &[u8], na_mm: f64) -> (f64, f64, f64) {
        let mut dh = 0.0;
        let mut ds = 0.0;
        for w in arm.windows(2) {
            if let Some((h, s)) = nn_dh_ds(w[0], w[1]) {
                dh += h;
                ds += s;
            }
        }
        if arm[0] == b'G' || arm[0] == b'C' {
            dh += INIT_DH_GC;
            ds += INIT_DS_GC;
        } else {
            dh += INIT_DH_AT;
            ds += INIT_DS_AT;
        }
        let last = arm[arm.len() - 1];
        if last == b'G' || last == b'C' {
            dh += INIT_DH_GC;
            ds += INIT_DS_GC;
        } else {
            dh += INIT_DH_AT;
            ds += INIT_DS_AT;
        }
        ds += salt_ds(arm.len(), na_mm);
        let dg = dh - 310.15 * ds / 1000.0;
        (dg, dh, ds)
    }

    fn td(dh: f64, ds: f64, c_m: f64) -> f64 {
        let denom = ds / 1000.0 + R_GAS * c_m.ln() / 1000.0;
        if denom >= 0.0 {
            return 99.0;
        }
        dh / denom - 273.15
    }

    fn has_homopolymer(arm: &[u8], k: usize) -> bool {
        if arm.len() < k {
            return false;
        }
        for w in arm.windows(k) {
            let b = w[0];
            if matches!(b, b'A' | b'C' | b'G' | b'T') && w.iter().all(|&x| x == b) {
                return true;
            }
        }
        false
    }

    pub fn hairpin(seq: &str, na_mm: f64, _c_m: f64) -> (f64, f64, f64) {
        let s = seq.as_bytes();
        let n = s.len();
        let min_stem = 3usize;
        let min_loop = 3usize;
        let max_loop = 30usize;
        let mut best = (0.0_f64, 0.0_f64, 0.0_f64);
        if n <= 2 * min_loop {
            return best;
        }
        for p in 0..(n - 2 * min_loop) {
            let s_max = 9.min((n - p) / 2);
            if s_max < min_stem {
                continue;
            }
            for stem_len in min_stem..=s_max {
                let arm = &s[p..p + stem_len];
                if has_homopolymer(arm, 4) {
                    continue;
                }
                let rcar = rc_bytes(arm);
                let mut q = p + stem_len + min_loop;
                while q + stem_len <= n {
                    if &s[q..q + stem_len] == rcar.as_slice() {
                        let loop_len = q - (p + stem_len);
                        if loop_len > max_loop {
                            break;
                        }
                        let (mut dg, dh, ds) = stem_thermo(arm, na_mm);
                        dg += loop_pen(loop_len);
                        if dg < best.0 {
                            best = (dg, dh, ds);
                        }
                        break;
                    }
                    q += 1;
                }
            }
        }
        best
    }

    fn duplex(a: &[u8], b: &[u8], na_mm: f64, min_run: usize) -> (f64, f64, f64) {
        let rcb = rc_bytes(b);
        let la = a.len() as isize;
        let lb = rcb.len() as isize;
        let mut best = (0.0_f64, 0.0_f64, 0.0_f64);
        for shift in -(lb - 1)..la {
            let i0 = 0.max(shift);
            let i1 = la.min(lb + shift);
            if (i1 - i0) < min_run as isize {
                continue;
            }
            let mut st: Option<usize> = None;
            for i in i0..=i1 {
                let m = i < i1 && a[i as usize] == rcb[(i - shift) as usize];
                if m && st.is_none() {
                    st = Some(i as usize);
                } else if !m {
                    if let Some(start) = st.take() {
                        let end = i as usize;
                        if end - start >= min_run {
                            let (dg, dh, ds) = stem_thermo(&a[start..end], na_mm);
                            if dg < best.0 {
                                best = (dg, dh, ds);
                            }
                        }
                    }
                }
            }
        }
        best
    }

    pub fn homodimer(seq: &str, na_mm: f64, c_m: f64) -> (f64, f64) {
        let b = seq.as_bytes();
        let (mut dg, dh, mut ds) = duplex(b, b, na_mm, 3);
        if b == rc_bytes(b).as_slice() && ds != 0.0 {
            ds += 1.4;
            dg = dh - 310.15 * ds / 1000.0;
        }
        let t = if ds != 0.0 { td(dh, ds, c_m) } else { 0.0 };
        (dg, t)
    }

    pub fn heterodimer(a: &str, b: &str, na_mm: f64, c_m: f64) -> (f64, f64) {
        let (dg, dh, ds) = duplex(a.as_bytes(), b.as_bytes(), na_mm, 3);
        let t = if ds != 0.0 { td(dh, ds, c_m) } else { 0.0 };
        (dg, t)
    }

    pub fn tm(seq: &str, na_mm: f64, c_m: f64) -> f64 {
        let b = seq.as_bytes();
        if b.len() < 2 {
            return 0.0;
        }
        let mut dh = 0.0;
        let mut ds = 0.0;
        for w in b.windows(2) {
            let Some((h, s)) = nn_dh_ds(w[0], w[1]) else {
                return 0.0;
            };
            dh += h;
            ds += s;
        }
        ds += salt_ds(b.len(), na_mm);
        dh * 1000.0 / (ds + R_GAS * c_m.ln()) - 273.15
    }
}
