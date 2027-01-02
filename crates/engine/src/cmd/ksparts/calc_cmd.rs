//! `kscalc` 명령 — 8탭 기계요소 설계 계산기(볼트·축·키·베어링·기어·V벨트·스프링·덕트·풍량) 실행과 도면 삽입용 요약표.
//!
//! - JSON만 주면 계산 결과 JSON을 돌려준다(도면을 바꾸지 않는다).
//! - `at: [x, y]` 를 함께 주면 요약표(제목 + 입력·결과·판정 2열 표)를 그 위치(왼쪽 위)에 삽입한다.
//! - 대화상자 버튼은 [`Session::start_kscalc_placement`] 로 클릭 위치에 표를 놓는다.

use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::{calc_json, calc_table_drawing, compute_calc_json, insert_ksparts, translate_drawing};
use crate::cmd::{CommandSpec, bad, point_param};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

fn text_height_param(p: &Value) -> std::result::Result<f64, String> {
    match p.get("textHeight").or_else(|| p.get("height")) {
        None | Some(Value::Null) => Ok(3.0),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| "`textHeight`은(는) 숫자여야 합니다".to_string()),
    }
}

fn at_param(p: &Value) -> Result<Option<Vec2>> {
    match p.get("at") {
        None | Some(Value::Null) => Ok(None),
        Some(_) => point_param(p, "at").map(Some).ok_or_else(|| bad("kscalc", "`at`은(는) [x, y] 좌표여야 합니다")),
    }
}

fn run_calc(s: &mut Session, p: &Value) -> Result<Value> {
    let res = compute_calc_json(p).map_err(|m| bad("kscalc", m))?;
    let at = at_param(p)?;
    let text_h = text_height_param(p).map_err(|m| bad("kscalc", m))?;
    let mut info = match calc_json(&res) {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    if let Some(at) = at {
        let drawing = calc_table_drawing(&res, text_h).map_err(|m| bad("kscalc", m))?;
        let moved = translate_drawing(&drawing, at);
        let handles = insert_ksparts(s, &moved, Vec2::ZERO)?;
        info.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
        info.insert("tableBounds".into(), json!([moved.bounds.min.x, moved.bounds.min.y, moved.bounds.max.x, moved.bounds.max.y]));
        info.insert("tableRows".into(), json!(res.inputs.len() + res.results.len() + 4));
        s.echo(format!("{}: 요약표 객체 {}개를 삽입했습니다. ({})", res.title, handles.len(), res.verdict.label()));
    } else {
        s.echo(format!("{}: {}", res.title, res.summary));
    }
    Ok(Value::Object(info))
}

/// Command specifications of `kscalc`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("kscalc", "KS design calculator (bolt, shaft, key, bearing, gear, V-belt, spring, duct)...", run_calc)
            .alias(&["ks-calc"])
            .params(
                "Design calculator with 8 tabs. Common: {tab: bolt|shaft|key|bearing|gear|vbelt|spring|duct (default bolt), at?: [x, y] (insert the summary table with its top-left corner here), textHeight?: mm (default 3.0)}. \
                 bolt: {size: M3..M36 (default M12), grade: 4.8|8.8|10.9|12.9|A2-70|A4-80, K?: nut factor (default 0.20), T?: torque N·m or F?: preload kN, V?: shear kN, planes?: 1} → F, T, As, σt, τ, σvm, yieldMPa (Re), tensileMPa (Rm), gradeStandard, safetyFactor, verdict. ISO 898-1: 8.8 is Re 640/Rm 800 MPa up to M16 and Re 660/Rm 830 MPa above M16 (automatic). ISO 3506-1 stainless A2-70 (Re 450/Rm 700 MPa) and A4-80 (Re 600/Rm 800 MPa) are M20-and-below minimum reference values (check the maker's catalog; M20+ warns). \
                 shaft: {P: kW, N: rpm, M?: bending N·m, material?: SM45C|SM45C_fatigue|SCM440|SCM440_fatigue|SUS304|SUS304_fatigue|SUS316|SUS316_fatigue|SS400|SS400_fatigue | tauA?: MPa, d?: chosen mm} → T, equivTorqueNm, dMinMm, tauActualMPa, safetyFactor. SUS316, SUS316_fatigue and SS400_fatigue (31 MPa) are reference values — check the maker's catalog. \
                 key: {T: torque N·m, d: shaft mm, size?: b×h (auto from d), L?: mm, material?: S45C|S45C_fatigue|SS400|SS400_fatigue|SUS304|SUS304_fatigue or tauA?/sigmaA?: MPa} → keySize, tangentialForceN, tauMPa, sigmaBearingMPa, lMinMm, safety*. SUS304 (39/68 MPa) and SUS304_fatigue (26/45 MPa) are reference values; lower σa for cast-iron or aluminum hubs. \
                 bearing: {bearing: 6000..6310 (default 6204), C?: dynamic kN, C0?: static kN, Fr: kN, Fa?: kN, P?: equivalent kN, fd?: load factor (1.2), N: rpm, targetHours?: h (20000)} → P, Pd, L10, L10h. \
                 gear: {m, z1, z2, alpha?: deg (20), b?: face mm, T?: torque N·m, material?: S45C|S45C_static|SCM440|SUS304|GC200|MC_NYLON or sigmaA?: MPa} → d1/d2, da1/da2, df1/df2, db1/db2, centerDistance, ratio, circularPitch, Lewis bendingMPa. GC200 cast iron (40 MPa) and MC_NYLON nylon resin (25 MPa) are conservative reference values — check the maker's catalog. \
                 vbelt: {section: M|A|B|C, D1, D2, C?: center mm or L?: belt length mm, N1: rpm} → L, C, theta1Deg, thetaMinDeg, beltSpeed, ratio, N2. \
                 spring: {kind?: compression|tension|torsion (default compression), material?: swp_b|swp_a|swc|sus304_wpb|sup9|sup10|pbw|custom (default swp_b), d: wire mm, D?: mean dia mm (or D2/D1), Na: active turns, Nt?: total turns (compression; default follows end), L0?: free length mm (compression), end?: closed_ground|closed|open (default closed_ground), delta?: working deflection mm, P?: working load N (overrides delta), Fi?: initial tension N (tension, default 10), theta?: working angle deg (torsion, default 90), G?: GPa, E?: GPa, sigmaB?: MPa, tauA?: MPa, sigmaA?: MPa}. \
                 Compression reuses KS B 2402 / Wahl (k, Hs, C, K, P, tauMPa, tauAllowMPa, safety, slenderness L0/D); tension: k = G·d⁴/(8·D³·Na), P = Fi + k·delta, tau = K·8·P·D/(π·d³), n = tauA/tau (hook bending/torsion stress is NOT included — check separately, reference values); torsion: kθ = E·d⁴/(64·D·Na) (kRad N·mm/rad, kDeg N·mm/deg), M = kθ·theta, sigma = Ki·32·M/(π·d³), Ki = (4C²−C−1)/(4C(C−1)), n = sigmaA/sigma (E 206/193/110 GPa and sigmaA = 0.50·sigmaB are reference values). \
                 duct: {shape?: circle|rect (default circle), flowMode?: n2a (Nm³/min → Am³/min, default) | a2n (Am³/min → Nm³/min), Q: m³/min, T?: gas temp ℃ (default 60), Pg?: gauge pressure (default 0, unit pgUnit: mmAq default | Pa | kPa), P0?: reference atmospheric pressure Pa (default 101325), ref?: n (0 ℃ Nm³, 1.293 kg/m³, default) | s20 (20 ℃, 1.204 kg/m³), D?: circle inside diameter mm (default 350) | W?, H?: rect mm (default 400×300), dust?: vapor|fume|fine_light|dry_dust|general|heavy|wet_heavy (default general), vTarget?: m/s (default 19), material?: galvanized|steel|stainless|pvc (roughness ε preset) or epsilon?: mm, L: straight length m (default 20), Leq?: equivalent length m, zeta?: local loss Σζ} → Q_a = Q_n·(P0/Pa)·(Ta/T0) (ideal gas), ρ = ρ0·(Pa/P0)·(T0/Ta), μ by Sutherland, A = πD²/4 or W·H, D_h = 2WH/(W+H), D_e = 1.30·(W·H)^0.625/(W+H)^0.25 (Huebscher), v = Q_a/A, Re = ρ·v·D_h/μ, f (64/Re laminar; Swamee-Jain turbulent), P_d = 0.5·ρ·v², ΔP = (f·(L+Leq)/D_e + Σζ)·P_d, 1 mmAq = 9.80665 Pa, verdict by ACGIH dust conveying velocity (too slow = NG, too fast = Warn). Returns qN, qA, qAM3s, rho, muPas, nuM2s, areaM2, dHydraulicMm, dEquivalentMm, velocity, reynolds, frictionFactor, dynamicPressurePa, frictionLossPa, minorLossPa, equivalentLengthLossPa, totalLossPa, lossPerMeterPa, lossPerMeterMmAq, vMin, vMax, dReqMm, dRecMm/hRecMm, vRec, verdict. NG recommendations pick the nearest standard diameter (or height) with a recomputed OK result. \
                 Returns {tab, title, subtitle, inputs:[{label,value,unit}], results:[...], checks, verdict, verdictLabel, summary, ...values, handles?, tableBounds?, tableRows?}. Without parameters the app opens the design-calculator palette",
            ),
    ]
}

/// Interactive placement of the summary table: one click inserts it at the picked top-left corner.
struct KsCalcM {
    drawing: super::KsDrawing,
    title: String,
}

impl Interactive for KsCalcM {
    fn name(&self) -> &'static str {
        "KSCALC"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Specify calculation table top-left corner (Esc to cancel)", Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            Input::Point(p) => {
                let handles = insert_ksparts(s, &self.drawing, p)?;
                s.echo(format!("{}: 요약표 객체 {}개를 삽입했습니다.", self.title, handles.len()));
                Ok(Step::Cancel)
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        super::drawing_entities(s, &self.drawing, cursor).into_iter().map(|(k, _)| k).collect()
    }
}

impl Session {
    /// Start interactive placement of the calculation summary table for `params` (same JSON as the
    /// `kscalc` command without `at`): the table is computed now and follows the cursor; a click
    /// inserts it at the top-left corner and ends the command.
    pub fn start_kscalc_placement(&mut self, params: &Value) -> Result<()> {
        let res = compute_calc_json(params).map_err(|m| bad("kscalc", m))?;
        let text_h = text_height_param(params).map_err(|m| bad("kscalc", m))?;
        let drawing = calc_table_drawing(&res, text_h).map_err(|m| bad("kscalc", m))?;
        let enabled = crate::find_command("kscalc").map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled);
        self.launch_interactive("kscalc", enabled, Box::new(KsCalcM { drawing, title: res.title }))
    }
}
