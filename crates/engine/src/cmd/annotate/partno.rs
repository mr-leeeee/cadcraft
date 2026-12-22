//! PARTNO (Util ▸ Part Number): a part-number balloon — an arrow-tipped leader from the first
//! point to a numbered circle at the second. The number grows with every balloon placed in the
//! session, and a whole number typed at either prompt is the next balloon's number.

use cadcraft_doc::{Drawing, HAlign, VAlign};

use super::common::style;
use super::leader::sizes;
use super::{Accept, EntityKind, Handle, Input, Interactive, Prompt, Result, Session, Step, Value, Vec2, bad, json, v3};
use crate::cmd::machines::{SelOutcome, SelectPhase};

/// Where PARTNO is in its prompts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    /// The arrow point.
    Arrow,
    /// The balloon point.
    Balloon,
}

/// The balloon's text height: the dimension style's text height, TEXTSIZE when it has none.
fn text_height(s: &Session) -> f64 {
    let z = sizes(s).text;
    if z.is_finite() && z > 0.0 {
        return z;
    }
    let t = s.doc().map(|d| d.header.f64("TEXTSIZE", 0.2)).unwrap_or(0.2);
    if t.is_finite() && t > 0.0 { t } else { 0.2 }
}

/// The leader, circle and number text of one balloon numbered `n` at `at`; also the preview while
/// the balloon point is being placed. The circle grows with the number's digits so the text fits.
fn balloon(s: &Session, arrow: Vec2, at: Vec2, n: u64) -> Vec<EntityKind> {
    let z = sizes(s);
    let h = if z.text.is_finite() && z.text > 0.0 { z.text } else { text_height(s) };
    let label = n.to_string();
    let r = h * (1.1 + 0.4 * (label.len().saturating_sub(2)) as f64);
    let mut out = Vec::with_capacity(3);
    let d = at - arrow;
    // The leader stops at the circle's edge; a balloon on its own arrow has no leader.
    if d.len() > 1e-12 {
        let edge = at - d.normalized() * r;
        out.push(EntityKind::Leader(cadcraft_doc::Leader {
            vertices: vec![v3(arrow), v3(edge)],
            arrow: true,
            spline: false,
            style: style(s),
            overrides: s.doc().map(|d| d.dim_overrides()).unwrap_or_default(),
        }));
    }
    out.push(crate::cmd::helpers::circle(at, r));
    out.push(crate::cmd::draw::make_text(s, &z.text_style, at, &label, h, 0.0, (HAlign::Center, VAlign::Middle)));
    out
}

/// Place one balloon's entities; their handles.
fn add_balloon(s: &mut Session, arrow: Vec2, at: Vec2, n: u64) -> Result<Vec<Handle>> {
    let ks = balloon(s, arrow, at, n);
    let mut hs = Vec::with_capacity(ks.len());
    for k in ks {
        hs.push(s.add_entity(k)?);
    }
    Ok(hs)
}

/// PARTNO's JSON form: one balloon at `arrow` → `balloon`, numbered `number` (the session's next
/// number when left out). The handles of the leader, circle and text.
pub(super) fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let arrow = super::point_param(p, "arrow").ok_or_else(|| bad("partno", "`arrow` is required"))?;
    let at = super::point_param(p, "balloon").ok_or_else(|| bad("partno", "`balloon` is required"))?;
    let number = match p.get("number").and_then(Value::as_f64) {
        Some(n) if n.is_finite() && n >= 0.0 && n.fract() == 0.0 => n as u64,
        Some(_) => return Err(bad("partno", "`number` must be a whole number from 0")),
        None => s.last_used.partno_next,
    };
    let hs = add_balloon(s, arrow, at, number)?;
    s.last_used.partno_next = number.saturating_add(1);
    Ok(json!({ "handles": hs.iter().map(|h| h.hex()).collect::<Vec<_>>() }))
}

pub(super) struct PartNoM {
    ask: Ask,
    arrow: Vec2,
    /// The number the next balloon gets.
    next: u64,
}

impl PartNoM {
    /// Starts at the number the last PARTNO left off at.
    pub(super) fn new(s: &Session) -> Self {
        PartNoM { ask: Ask::Arrow, arrow: Vec2::ZERO, next: s.last_used.partno_next }
    }
    fn remember(&self, s: &mut Session) {
        s.last_used.partno_next = self.next;
    }
}

impl Interactive for PartNoM {
    fn name(&self) -> &'static str {
        "PARTNO"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match self.ask {
            Ask::Arrow => Prompt::new("Specify arrow point", Accept::POINT_OR_NUMBER),
            Ask::Balloon => Prompt::new("Specify balloon point", Accept::POINT_OR_NUMBER).base(self.arrow),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match self.ask {
            Ask::Arrow => match i {
                Input::Point(p) => {
                    self.arrow = p;
                    self.ask = Ask::Balloon;
                }
                // A typed whole number is the next balloon's number.
                Input::Text(t) => match t.trim().parse::<u64>() {
                    Ok(n) => self.next = n,
                    _ => s.echo("Requires a point or a part number."),
                },
                // Enter or Esc ends the command; balloons placed so far stay.
                _ => {
                    self.remember(s);
                    return Ok(Step::Done);
                }
            },
            Ask::Balloon => match i {
                Input::Point(p) => {
                    add_balloon(s, self.arrow, p, self.next)?;
                    self.next = self.next.saturating_add(1);
                    // The next balloon follows at once.
                    self.ask = Ask::Arrow;
                }
                Input::Text(t) => match t.trim().parse::<u64>() {
                    Ok(n) => self.next = n,
                    _ => s.echo("Requires a point or a part number."),
                },
                _ => {
                    self.remember(s);
                    return Ok(Step::Done);
                }
            },
        }
        Ok(Step::Continue)
    }
    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        if self.ask == Ask::Balloon { balloon(s, self.arrow, cursor, self.next) } else { Vec::new() }
    }
    fn cancelled(&mut self, s: &mut Session) {
        self.remember(s);
    }
}

/// How `partno.align` lines up the balloons: `Horizontal` gives every balloon circle one Y (X
/// spreads them along the line); `Vertical` gives them one X (Y spreads them along the line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlignMode {
    Horizontal,
    Vertical,
}

impl AlignMode {
    fn parse(s: &str) -> Option<Self> {
        let t = s.trim().to_ascii_lowercase();
        if t.starts_with('h') {
            Some(Self::Horizontal)
        } else if t.starts_with('v') {
            Some(Self::Vertical)
        } else {
            None
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }

    /// The coordinate this mode lines up (Y for horizontal, X for vertical).
    fn axis(self, p: Vec2) -> f64 {
        match self {
            Self::Horizontal => p.y,
            Self::Vertical => p.x,
        }
    }

    /// `p` with the lined-up coordinate set to `v`.
    fn with_axis(self, p: Vec2, v: f64) -> Vec2 {
        match self {
            Self::Horizontal => Vec2::new(p.x, v),
            Self::Vertical => Vec2::new(v, p.y),
        }
    }

    /// The coordinate along the line (X for horizontal, Y for vertical): where neighbouring
    /// balloons are kept apart.
    fn along(self, p: Vec2) -> f64 {
        match self {
            Self::Horizontal => p.x,
            Self::Vertical => p.y,
        }
    }

    /// `p` with the along-the-line coordinate set to `v`.
    fn with_along(self, p: Vec2, v: f64) -> Vec2 {
        match self {
            Self::Horizontal => Vec2::new(v, p.y),
            Self::Vertical => Vec2::new(p.x, v),
        }
    }
}

/// One part-number balloon: the circle, the number text at its centre and (when it has one) the
/// leader whose last vertex meets the circle's rim.
#[derive(Clone, Debug)]
struct Balloon {
    circle: Handle,
    text: Handle,
    leader: Option<Handle>,
    center: Vec2,
    radius: f64,
}

/// Whether a text sits at (or very near) the balloon circle's centre.
fn text_at_center(p: Vec2, c: Vec2, r: f64) -> bool {
    p.dist(c) <= (r * 0.5).max(1e-9)
}

/// Whether a leader's last vertex meets the balloon circle's rim.
fn leader_at_rim(p: Vec2, c: Vec2, r: f64) -> bool {
    (p.dist(c) - r).abs() <= (r * 0.5).max(1e-9)
}

/// Recognise the balloons among the selected objects: every selected `Circle` with a `Text` at its
/// centre, and the `Leader` (if any) ending at its rim. A selected companion is preferred; when
/// none was selected, the circle's own text and leader are found in the drawing.
fn find_balloons(doc: &Drawing, handles: &[Handle]) -> Vec<Balloon> {
    let mut circles: Vec<(Handle, Vec2, f64)> = Vec::new();
    let mut texts: Vec<(Handle, Vec2, bool)> = Vec::new();
    let mut leaders: Vec<(Handle, Vec2, bool)> = Vec::new();
    let mut seen: std::collections::HashSet<Handle> = std::collections::HashSet::new();
    let mut companions: Vec<(Handle, bool)> = Vec::new();
    for &h in handles {
        let Some(e) = doc.entity(h) else { continue };
        match &e.kind {
            EntityKind::Circle(c) => {
                circles.push((h, c.center.xy(), c.radius));
                seen.insert(h);
            }
            EntityKind::Text(_) | EntityKind::Leader(_) if seen.insert(h) => companions.push((h, true)),
            _ => {}
        }
    }
    // Companions of a selected circle that were not selected themselves: its text and leader in
    // the same space move with it, or the balloon would come apart.
    let mut spaces: Vec<cadcraft_doc::Space> = Vec::new();
    for (h, ..) in &circles {
        if let Some(sp) = doc.space_of(*h)
            && !spaces.contains(&sp)
        {
            spaces.push(sp);
        }
    }
    for sp in &spaces {
        if let Some(store) = doc.space(sp) {
            for e in store.iter() {
                if matches!(e.kind, EntityKind::Text(_) | EntityKind::Leader(_)) && seen.insert(e.handle) {
                    companions.push((e.handle, false));
                }
            }
        }
    }
    for (h, selected) in companions {
        let Some(e) = doc.entity(h) else { continue };
        match &e.kind {
            EntityKind::Text(t) => texts.push((h, t.insert.xy(), selected)),
            EntityKind::Leader(l) => {
                if l.vertices.len() >= 2
                    && let Some(v) = l.vertices.last()
                {
                    leaders.push((h, v.xy(), selected));
                }
            }
            _ => {}
        }
    }
    let mut used_text: std::collections::HashSet<Handle> = std::collections::HashSet::new();
    let mut used_leader: std::collections::HashSet<Handle> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (ch, c, r) in circles {
        let pick_text = texts
            .iter()
            .filter(|(h, p, _)| !used_text.contains(h) && text_at_center(*p, c, r))
            .min_by(|a, b| b.2.cmp(&a.2).then(a.1.dist(c).total_cmp(&b.1.dist(c))))
            .copied();
        let Some((th, ..)) = pick_text else { continue };
        used_text.insert(th);
        let pick_leader = leaders
            .iter()
            .filter(|(h, p, _)| !used_leader.contains(h) && leader_at_rim(*p, c, r))
            .min_by(|a, b| b.2.cmp(&a.2).then(a.1.dist(c).total_cmp(&b.1.dist(c))))
            .copied();
        let leader = pick_leader.map(|(h, ..)| h);
        if let Some(lh) = leader {
            used_leader.insert(lh);
        }
        out.push(Balloon { circle: ch, text: th, leader, center: c, radius: r });
    }
    out
}

/// Line up `handles`' balloons along `mode` at `at` (else at the mean of their centres). The
/// circles and number texts move by the same offset; each leader keeps its arrow end fixed and
/// meets the moved circle's rim again.
///
/// Since every circle ends on one line, balloons that were near each other along that line would
/// land on top of each other. They are pushed apart just far enough: each neighbouring pair keeps
/// `r_prev + r_curr + max(r_prev, r_curr) * 0.4` between centres (the two radii plus a small gap),
/// moving only the balloons that are too close and only forward along the line, so balloons that
/// already had room stay where they were.
fn apply_align(s: &mut Session, handles: &[Handle], mode: AlignMode, at: Option<Vec2>) -> Result<Value> {
    let (balloons, arrow_along) = {
        let doc = s.doc()?;
        let balloons = find_balloons(doc, handles);
        // The arrow point's coordinate along the line, for a deterministic order on ties.
        let arrow_along: Vec<f64> = balloons
            .iter()
            .map(|b| {
                b.leader
                    .and_then(|lh| match doc.entity(lh).map(|e| &e.kind) {
                        Some(EntityKind::Leader(l)) => l.vertices.first().map(|v| mode.along(v.xy())),
                        _ => None,
                    })
                    .unwrap_or(f64::INFINITY)
            })
            .collect();
        (balloons, arrow_along)
    };
    if balloons.is_empty() {
        return Err(bad("partno.align", "no part-number balloons in the selection"));
    }
    let reference = match at {
        Some(p) => mode.axis(p),
        None => {
            let sum: f64 = balloons.iter().map(|b| mode.axis(b.center)).sum();
            sum / balloons.len() as f64
        }
    };
    // Visit the balloons in order along the line; equal positions are broken by the arrow point's
    // coordinate and then the circle handle, so the result never depends on selection order.
    let mut order: Vec<usize> = (0..balloons.len()).collect();
    order.sort_by(|&i, &j| {
        mode.along(balloons[i].center)
            .total_cmp(&mode.along(balloons[j].center))
            .then_with(|| arrow_along[i].total_cmp(&arrow_along[j]))
            .then_with(|| balloons[i].circle.cmp(&balloons[j].circle))
    });
    let radius = |b: &Balloon| if b.radius.is_finite() && b.radius > 0.0 { b.radius } else { 0.0 };
    let mut along = vec![0.0; balloons.len()];
    for (k, &i) in order.iter().enumerate() {
        let want = mode.along(balloons[i].center);
        along[i] = if k == 0 {
            want
        } else {
            let p = order[k - 1];
            let r_prev = radius(&balloons[p]);
            let r_cur = radius(&balloons[i]);
            let min_gap = r_prev + r_cur + r_prev.max(r_cur) * 0.4;
            let prev = along[p];
            if want - prev < min_gap { prev + min_gap } else { want }
        };
    }
    let doc = s.doc_mut()?;
    for (i, b) in balloons.iter().enumerate() {
        let new_center = mode.with_along(mode.with_axis(b.center, reference), along[i]);
        let delta = new_center - b.center;
        if delta.len() <= 1e-12 {
            continue;
        }
        doc.modify_entity(b.circle, |e| {
            if let EntityKind::Circle(c) = &mut e.kind {
                c.center.x += delta.x;
                c.center.y += delta.y;
            }
        })?;
        doc.modify_entity(b.text, |e| {
            if let EntityKind::Text(t) = &mut e.kind {
                t.insert.x += delta.x;
                t.insert.y += delta.y;
                if let Some(a) = &mut t.align_pt {
                    a.x += delta.x;
                    a.y += delta.y;
                }
            }
        })?;
        if let Some(lh) = b.leader {
            doc.modify_entity(lh, |e| {
                if let EntityKind::Leader(l) = &mut e.kind
                    && l.vertices.len() >= 2
                {
                    let arrow = l.vertices[0].xy();
                    let last = l.vertices.len() - 1;
                    // An elbow (if the leader has one) follows the balloon; the arrow stays put.
                    for v in &mut l.vertices[1..last] {
                        v.x += delta.x;
                        v.y += delta.y;
                    }
                    let d = new_center - arrow;
                    if d.len() > 1e-12 {
                        let edge = new_center - d.normalized() * b.radius;
                        l.vertices[last].x = edge.x;
                        l.vertices[last].y = edge.y;
                    }
                }
            })?;
        }
    }
    Ok(json!({ "aligned": balloons.len(), "mode": mode.name(), "reference": reference }))
}

/// PARTNO.ALIGN's JSON form: `{handles?, mode: "horizontal" | "vertical", at?: [x, y]}`.
pub(super) fn run_align(s: &mut Session, p: &Value) -> Result<Value> {
    let id = "partno.align";
    let handles = super::targets(s, p)?;
    let mode =
        p.get("mode").and_then(Value::as_str).and_then(AlignMode::parse).ok_or_else(|| bad(id, "`mode` must be \"horizontal\" or \"vertical\""))?;
    let at = match p.get("at") {
        None | Some(Value::Null) => None,
        Some(_) => Some(super::point_param(p, "at").ok_or_else(|| bad(id, "`at` must be a point [x, y]"))?),
    };
    apply_align(s, &handles, mode, at)
}

/// Where PARTNO.ALIGN is in its prompts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlignAsk {
    Select,
    Direction,
    Point,
}

pub(super) struct PartNoAlignM {
    ask: AlignAsk,
    sel: SelectPhase,
    handles: Vec<Handle>,
    mode: Option<AlignMode>,
}

impl PartNoAlignM {
    pub(super) fn new() -> Self {
        PartNoAlignM { ask: AlignAsk::Select, sel: SelectPhase::default(), handles: Vec::new(), mode: None }
    }
}

impl Interactive for PartNoAlignM {
    fn name(&self) -> &'static str {
        "PARTNO.ALIGN"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        // A pickfirst selection is used at once; otherwise ask for the balloons.
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            self.handles = self.sel.picked.clone();
            self.ask = AlignAsk::Direction;
        } else {
            self.ask = AlignAsk::Select;
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match self.ask {
            AlignAsk::Select => self.sel.prompt(),
            AlignAsk::Direction => Prompt::new("Select alignment direction", Accept::TEXT).kw(&["Horizontal", "Vertical"]).default("Horizontal"),
            AlignAsk::Point => Prompt::new("Specify alignment point", Accept::POINT),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match self.ask {
            AlignAsk::Select => match self.sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Done),
                SelOutcome::Done(hs) => {
                    self.handles = hs;
                    self.ask = AlignAsk::Direction;
                    Ok(Step::Continue)
                }
            },
            AlignAsk::Direction => {
                let mode = match &i {
                    Input::Keyword(k) => AlignMode::parse(k),
                    Input::Text(t) => AlignMode::parse(t),
                    Input::Enter => Some(AlignMode::Horizontal),
                    Input::Cancel => return Ok(Step::Cancel),
                    _ => None,
                };
                match mode {
                    Some(m) => {
                        self.mode = Some(m);
                        self.ask = AlignAsk::Point;
                        Ok(Step::Continue)
                    }
                    None => {
                        s.echo("Requires Horizontal or Vertical.");
                        Ok(Step::Continue)
                    }
                }
            }
            AlignAsk::Point => {
                let Some(mode) = self.mode else { return Ok(Step::Cancel) };
                let at = match i {
                    Input::Point(p) => Some(p),
                    Input::Enter => None,
                    Input::Cancel => return Ok(Step::Cancel),
                    _ => {
                        s.echo("Requires a point.");
                        return Ok(Step::Continue);
                    }
                };
                let hs = std::mem::take(&mut self.handles);
                let r = apply_align(s, &hs, mode, at)?;
                let n = r["aligned"].as_u64().unwrap_or(0);
                s.echo(format!("Aligned {n} balloons."));
                Ok(Step::Done)
            }
        }
    }
}
