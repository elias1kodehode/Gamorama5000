//! Bounded native stylesheet parser and cascade.
use super::tree::{WidgetId, WidgetTree};
use crate::Color;
use std::collections::BTreeMap;
use std::fmt;

pub const MAX_BYTES: usize = 262144;
type Vars = BTreeMap<String, String>;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub source: String,
    pub line: usize,
    pub column: usize,
    pub message: String,
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.source, self.line, self.column, self.message
        )
    }
}
impl std::error::Error for Diagnostic {}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Auto,
    Px(f32),
    Percent(f32),
}
/// Typed inline declarations use the same parser and cascade as stylesheet values.
#[derive(Clone, Copy, Debug)]
pub enum Property {
    Width(Length),
    Height(Length),
    Gap(f32),
    Padding(f32),
    Radius(f32),
    Visible(bool),
}
impl Property {
    pub(super) fn declaration(self) -> Result<(&'static str, String), String> {
        fn length(v: Length) -> String {
            match v {
                Length::Auto => "auto".into(),
                Length::Px(n) => format!("{n}px"),
                Length::Percent(n) => format!("{n}%"),
            }
        }
        let (key, value) = match self {
            Self::Width(v) => ("width", length(v)),
            Self::Height(v) => ("height", length(v)),
            Self::Gap(v) => ("gap", format!("{v}px")),
            Self::Padding(v) => ("padding", format!("{v}px")),
            Self::Radius(v) => ("border-radius", format!("{v}px")),
            Self::Visible(v) => ("visibility", if v { "visible" } else { "hidden" }.into()),
        };
        assign(&mut Style::default(), key, &value)?;
        Ok((key, value))
    }
}
impl Length {
    pub fn resolve(self, available: f32, auto: f32) -> f32 {
        match self {
            Self::Auto => auto,
            Self::Px(v) => v,
            Self::Percent(v) => available * v / 100.,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub background: Color,
    pub color: Color,
    pub border_color: Color,
    pub border: f32,
    pub radius: f32,
    pub line_height: Option<f32>,
    pub wrap: bool,
    pub ellipsis: bool,
    pub padding: [f32; 4],
    pub margin: [f32; 4],
    pub absolute: bool,
    pub left: Length,
    pub top: Length,
    pub width: Length,
    pub height: Length,
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub grow: f32,
    pub shrink: f32,
    pub gap: f32,
    pub row: bool,
    pub align: String,
    pub justify: String,
    pub visible: bool,
    pub scroll: bool,
    pub pointer: bool,
    pub font_size: f32,
    pub opacity: f32,
    pub outline: f32,
    pub outline_color: Color,
    pub text_align: String,
    pub vertical_align: String,
    pub(crate) vars: Vars,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            background: Color::rgba(0., 0., 0., 0.),
            color: Color::WHITE,
            border_color: Color::WHITE,
            border: 0.,
            radius: 0.,
            line_height: None,
            wrap: false,
            ellipsis: false,
            padding: [0.; 4],
            margin: [0.; 4],
            absolute: false,
            left: Length::Px(0.),
            top: Length::Px(0.),
            width: Length::Auto,
            height: Length::Auto,
            min: [0.; 2],
            max: [1e6; 2],
            grow: 0.,
            shrink: 1.,
            gap: 0.,
            row: false,
            align: "stretch".into(),
            justify: "start".into(),
            visible: true,
            scroll: false,
            pointer: true,
            font_size: 16.,
            opacity: 1.,
            outline: 0.,
            outline_color: Color::WHITE,
            text_align: "start".into(),
            vertical_align: "start".into(),
            vars: Vars::new(),
        }
    }
}
impl Style {
    /// Inherited custom properties as declared, before substitution into a typed value.
    pub fn custom_properties(&self) -> &BTreeMap<String, String> {
        &self.vars
    }
    pub(super) fn same_layout(&self, other: &Self) -> bool {
        self.absolute == other.absolute
            && self.left == other.left
            && self.top == other.top
            && self.width == other.width
            && self.height == other.height
            && self.min == other.min
            && self.max == other.max
            && self.padding == other.padding
            && self.margin == other.margin
            && self.border == other.border
            && self.gap == other.gap
            && self.grow == other.grow
            && self.shrink == other.shrink
            && self.row == other.row
            && self.align == other.align
            && self.justify == other.justify
            && self.scroll == other.scroll
            && self.visible == other.visible
            && self.pointer == other.pointer
            && self.font_size == other.font_size
            && self.line_height == other.line_height
    }
}
#[derive(Clone, Debug)]
struct Compound {
    parts: Vec<(char, String)>,
}
#[derive(Clone, Debug)]
struct Selector {
    chain: Vec<Compound>,
    direct: Vec<bool>,
    rank: [u16; 3],
}
fn ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}
impl Selector {
    fn parse(s: &str) -> Result<Self, String> {
        let mut chain = vec![];
        let mut direct = vec![];
        let mut rank = [0; 3];
        let mut rest = s.trim();
        while !rest.is_empty() {
            if chain.len() >= 16 {
                return Err("selector exceeds 16 compounds".into());
            }
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '>')
                .unwrap_or(rest.len());
            let mut part = &rest[..end];
            if part.is_empty() {
                return Err("expected selector".into());
            }
            let mut parts = vec![];
            while !part.is_empty() {
                let k = part.chars().next().unwrap();
                let prefix = matches!(k, '#' | '.' | ':' | '*');
                if prefix {
                    part = &part[1..];
                }
                if k == '*' {
                    parts.push(('*', String::new()));
                    continue;
                }
                let n = part.find(|c| !ident(c)).unwrap_or(part.len());
                if n == 0 {
                    return Err("expected selector identifier".into());
                }
                let name = &part[..n];
                if k == ':'
                    && !matches!(
                        name,
                        "root"
                            | "hover"
                            | "active"
                            | "focus"
                            | "focus-visible"
                            | "disabled"
                            | "selected"
                            | "checked"
                    )
                {
                    return Err(format!("unknown pseudo-class {name}"));
                }
                rank[match k {
                    '#' => 0,
                    '.' | ':' => 1,
                    _ => 2,
                }] += 1;
                parts.push((if prefix { k } else { 't' }, name.to_owned()));
                part = &part[n..];
            }
            chain.push(Compound { parts });
            rest = rest[end..].trim_start();
            if !rest.is_empty() {
                let child = rest.starts_with('>');
                direct.push(child);
                if child {
                    rest = rest[1..].trim_start();
                    if rest.is_empty() {
                        return Err("missing child selector".into());
                    }
                }
            }
        }
        if chain.is_empty() {
            return Err("empty selector".into());
        }
        Ok(Self {
            chain,
            direct,
            rank,
        })
    }
    fn matches(&self, tree: &WidgetTree, id: WidgetId) -> bool {
        if self.chain.len() == 1 {
            return self.chain[0]
                .parts
                .iter()
                .all(|(k, v)| tree.matches(id, *k, v));
        }
        // Dynamic programming keeps descendant/child combinations bounded even on deep trees.
        let mut path = vec![id];
        let mut parent = tree.parent(id);
        while let Some(p) = parent {
            path.push(p);
            parent = tree.parent(p);
        }
        let mut matches = vec![false; self.chain.len()];
        for &node in path.iter().rev() {
            let mut here = vec![false; matches.len()];
            for (i, c) in self.chain.iter().enumerate() {
                here[i] = (i == 0 || matches[i - 1])
                    && c.parts.iter().all(|(k, v)| tree.matches(node, *k, v));
            }
            if node == id {
                return *here.last().unwrap();
            }
            for i in 0..here.len() - 1 {
                matches[i] = here[i] || (!self.direct[i] && matches[i]);
            }
        }
        false
    }
}
#[derive(Clone, Debug)]
struct Decl {
    name: String,
    value: String,
    at: Diagnostic,
}
#[derive(Clone, Debug)]
struct Rule {
    selector: Selector,
    label: String,
    declarations: std::sync::Arc<[Decl]>,
}
#[derive(Default, Clone, Debug)]
pub struct Stylesheet {
    rules: Vec<Rule>,
}
fn diag(file: &str, s: &str, pos: usize, msg: impl Into<String>) -> Diagnostic {
    let prefix = &s[..pos];
    Diagnostic {
        source: file.into(),
        line: prefix.bytes().filter(|b| *b == b'\n').count() + 1,
        column: prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1,
        message: msg.into(),
    }
}
impl Stylesheet {
    pub fn parse(file: &str, bytes: &[u8]) -> Result<Self, Diagnostic> {
        if bytes.len() > MAX_BYTES {
            return Err(diag(file, "", 0, "stylesheet exceeds 256 KiB"));
        }
        let source = std::str::from_utf8(bytes).map_err(|e| {
            diag(
                file,
                std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap(),
                e.valid_up_to(),
                "invalid UTF-8",
            )
        })?;
        let mut clean = bytes.to_vec();
        let mut from = 0;
        while let Some(i) = source[from..].find("/*") {
            let start = from + i;
            let end = source[start + 2..]
                .find("*/")
                .ok_or_else(|| diag(file, source, start, "unterminated comment"))?
                + start
                + 4;
            for b in &mut clean[start..end] {
                if *b != b'\n' {
                    *b = b' ';
                }
            }
            from = end;
        }
        let clean = String::from_utf8(clean).unwrap();
        let mut rules = vec![];
        let mut off = 0;
        while off < clean.len() {
            let rest = clean[off..].trim_start();
            off = clean.len() - rest.len();
            if rest.is_empty() {
                break;
            }
            let open = rest
                .find('{')
                .ok_or_else(|| diag(file, source, off, "expected declaration block"))?;
            let body = &rest[open + 1..];
            let close = body
                .find('}')
                .ok_or_else(|| diag(file, source, off, "expected closing brace"))?;
            let mut pos = off + open + 1;
            let mut declarations = vec![];
            for decl in body[..close].split(';') {
                let at = pos + decl.len() - decl.trim_start().len();
                pos += decl.len() + 1;
                if decl.trim().is_empty() {
                    continue;
                }
                let (name, value) = decl
                    .split_once(':')
                    .ok_or_else(|| diag(file, source, at, "expected property: value"))?;
                let (name, value) = (name.trim(), value.trim());
                if value.is_empty()
                    || value.len() > 1024
                    || name.len() > 96
                    || !name.chars().all(ident)
                    || value.contains(['{', '}'])
                {
                    return Err(diag(file, source, at, "invalid declaration"));
                }
                if !name.starts_with("--") {
                    if !known(name) {
                        return Err(diag(
                            file,
                            source,
                            at,
                            format!("unsupported property {name}"),
                        ));
                    }
                    validate_value(name, value, 0).map_err(|e| diag(file, source, at, e))?;
                } else if value.starts_with("var(") {
                    validate_value(name, value, 0).map_err(|e| diag(file, source, at, e))?;
                }
                declarations.push(Decl {
                    name: name.into(),
                    value: value.into(),
                    at: diag(file, source, at, name),
                });
                if declarations.len() > 128 {
                    return Err(diag(file, source, at, "too many declarations"));
                }
            }
            let declarations: std::sync::Arc<[Decl]> = declarations.into();
            for selector in rest[..open].split(',') {
                if selector.len() > 512 || rules.len() >= 1024 {
                    return Err(diag(file, source, off, "selector budget exceeded"));
                }
                rules.push(Rule {
                    selector: Selector::parse(selector).map_err(|e| diag(file, source, off, e))?,
                    label: selector.trim().into(),
                    declarations: declarations.clone(),
                });
            }
            off += open + close + 2;
        }
        Ok(Self { rules })
    }
    pub fn append(&mut self, other: Self) -> Result<(), &'static str> {
        if self.rules.len() + other.rules.len() > 1024 {
            return Err("combined rule limit exceeded");
        }
        self.rules.extend(other.rules);
        Ok(())
    }
    pub(super) fn trace(&self, tree: &WidgetTree, id: WidgetId, key: &str) -> Vec<String> {
        let mut rules: Vec<_> = self
            .rules
            .iter()
            .filter(|r| r.selector.matches(tree, id))
            .collect();
        rules.sort_by_key(|r| r.selector.rank);
        let mut result = Vec::new();
        for rule in rules {
            for d in rule
                .declarations
                .iter()
                .filter(|d| canonical(&d.name) == canonical(key))
            {
                result.push(format!(
                    "{}:{}  {} {:?}  {}",
                    d.at.source, d.at.line, rule.label, rule.selector.rank, d.value
                ));
            }
        }
        if let Some(widget) = tree.widget(id) {
            for (_, value) in widget
                .overrides
                .iter()
                .filter(|(name, _)| canonical(name) == canonical(key))
            {
                result.push(format!("inline  {value}"));
            }
        }
        result
    }
    pub(crate) fn compute(
        &self,
        tree: &WidgetTree,
        id: WidgetId,
        parent: Option<&Style>,
        inline: &BTreeMap<String, String>,
    ) -> Result<(Style, Vec<String>), Diagnostic> {
        let mut style = Style::default();
        if let Some(p) = parent {
            style.color = p.color;
            style.font_size = p.font_size;
            style.line_height = p.line_height;
            style.wrap = p.wrap;
            style.vars.clone_from(&p.vars);
            style.text_align.clone_from(&p.text_align);
        }
        let mut matched: Vec<_> = self
            .rules
            .iter()
            .filter(|r| r.selector.matches(tree, id))
            .collect();
        matched.sort_by_key(|r| r.selector.rank);
        let mut values = BTreeMap::new();
        let mut labels = vec![];
        for r in matched {
            labels.push(r.label.clone());
            for d in r.declarations.iter() {
                values.insert(canonical(&d.name), (d.value.as_str(), Some(&d.at)));
            }
        }
        for (k, v) in inline {
            values.insert(canonical(k), (v, None));
        }
        for (&k, &(v, _)) in &values {
            if k.starts_with("--") {
                style.vars.insert(k.into(), v.into());
            }
        }
        for (k, (v, at)) in values {
            let failure = |msg: String| {
                let mut d = at.cloned().unwrap_or_else(|| diag("inline", "", 0, k));
                d.message = msg;
                d
            };
            if k.starts_with("--") {
                continue;
            }
            let resolved = resolve(v, &style.vars, &mut vec![])
                .map_err(failure)?
                .to_owned();
            assign(&mut style, k, &resolved).map_err(failure)?;
        }
        Ok((style, labels))
    }
}
fn var_parts(value: &str) -> Result<(&str, Option<&str>), String> {
    let inner = value
        .strip_prefix("var(")
        .and_then(|s| s.strip_suffix(')'))
        .ok_or("expected var(--name)")?;
    let (key, fallback) = inner
        .split_once(',')
        .map_or((inner.trim(), None), |(k, v)| (k.trim(), Some(v.trim())));
    if key.len() <= 2 || !key.starts_with("--") || !key.chars().all(ident) || fallback == Some("") {
        return Err("expected var(--name) or var(--name, value)".into());
    }
    Ok((key, fallback))
}

fn validate_value(name: &str, value: &str, depth: usize) -> Result<(), String> {
    if depth >= 16 {
        return Err("variable fallback exceeds 16 levels".into());
    }
    if value.starts_with("var(") {
        if let Some(fallback) = var_parts(value)?.1 {
            validate_value(name, fallback, depth + 1)?;
        }
    } else if !name.starts_with("--") {
        assign(&mut Style::default(), name, value)?;
    }
    Ok(())
}

fn resolve<'a>(value: &'a str, vars: &'a Vars, path: &mut Vec<&'a str>) -> Result<&'a str, String> {
    if !value.starts_with("var(") {
        return Ok(value);
    }
    let (key, fallback) = var_parts(value)?;
    if path.len() >= 16 || path.contains(&key) {
        return Err(format!("invalid or cyclic variable {key}"));
    }
    path.push(key);
    let next = vars
        .get(key)
        .map(String::as_str)
        .or(fallback)
        .ok_or_else(|| format!("unresolved {key}"))?;
    resolve(next, vars, path)
}
fn number(s: &str) -> Result<f32, String> {
    s.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && (0.0..=1e6).contains(v))
        .ok_or_else(|| format!("invalid finite nonnegative number {s}"))
}
fn px(s: &str) -> Result<f32, String> {
    if s == "0" {
        Ok(0.)
    } else {
        number(s.strip_suffix("px").ok_or("expected px")?)
    }
}
fn length(s: &str) -> Result<Length, String> {
    if s == "auto" {
        Ok(Length::Auto)
    } else if let Some(v) = s.strip_suffix('%') {
        Ok(Length::Percent(number(v)?))
    } else {
        px(s).map(Length::Px)
    }
}
fn color(s: &str) -> Result<Color, String> {
    if s == "transparent" {
        return Ok(Color::rgba(0., 0., 0., 0.));
    }
    let h = s.strip_prefix('#').ok_or("expected #rrggbb")?;
    if !matches!(h.len(), 6 | 8) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("expected #rrggbb or #rrggbbaa".into());
    }
    let n = |i| u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f32 / 255.;
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Ok(Color::rgba(
        linear(n(0)),
        linear(n(2)),
        linear(n(4)),
        if h.len() == 8 { n(6) } else { 1. },
    ))
}
fn edges(s: &str) -> Result<[f32; 4], String> {
    let vals = s
        .split_whitespace()
        .map(px)
        .collect::<Result<Vec<_>, _>>()?;
    match vals.as_slice() {
        [a] => Ok([*a; 4]),
        [v, h] => Ok([*v, *h, *v, *h]),
        [t, h, b] => Ok([*t, *h, *b, *h]),
        [t, r, b, l] => Ok([*t, *r, *b, *l]),
        _ => Err("expected 1 to 4 lengths".into()),
    }
}
fn canonical(name: &str) -> &str {
    if name == "overflow-y" {
        "overflow"
    } else {
        name
    }
}
fn known(k: &str) -> bool {
    matches!(
        k,
        "background"
            | "color"
            | "border-color"
            | "border-width"
            | "border-radius"
            | "line-height"
            | "white-space"
            | "text-overflow"
            | "font-family"
            | "font-weight"
            | "padding"
            | "margin"
            | "position"
            | "left"
            | "top"
            | "width"
            | "height"
            | "min-width"
            | "min-height"
            | "max-width"
            | "max-height"
            | "gap"
            | "flex-grow"
            | "flex-shrink"
            | "display"
            | "flex-direction"
            | "align-items"
            | "justify-content"
            | "overflow"
            | "overflow-y"
            | "font-size"
            | "opacity"
            | "pointer-events"
            | "visibility"
            | "outline"
            | "text-align"
            | "vertical-align"
    )
}
fn assign(s: &mut Style, k: &str, v: &str) -> Result<(), String> {
    match k {
        "background" => s.background = color(v)?,
        "color" => s.color = color(v)?,
        "border-color" => s.border_color = color(v)?,
        "border-width" => s.border = px(v)?,
        "border-radius" => s.radius = px(v)?,
        "line-height" => s.line_height = Some(px(v)?.max(1.)),
        "white-space" if matches!(v, "normal" | "nowrap") => s.wrap = v == "normal",
        "text-overflow" if matches!(v, "clip" | "ellipsis") => s.ellipsis = v == "ellipsis",
        "font-family" if matches!(v, "default" | "sans-serif") => {}
        "font-weight" if matches!(v, "normal" | "400") => {}
        "padding" => s.padding = edges(v)?,
        "margin" => s.margin = edges(v)?,
        "gap" => s.gap = px(v)?,
        "font-size" => {
            let size = px(v)?;
            if !(1.0..=256.0).contains(&size) {
                return Err("font-size must be in 1px..=256px".into());
            }
            s.font_size = size;
        }
        "position" if matches!(v, "absolute" | "relative") => s.absolute = v == "absolute",
        "top" => s.top = length(v)?,
        "left" => s.left = length(v)?,
        "width" => s.width = length(v)?,
        "height" => s.height = length(v)?,
        "min-width" => s.min[0] = px(v)?,
        "min-height" => s.min[1] = px(v)?,
        "max-width" => s.max[0] = px(v)?,
        "max-height" => s.max[1] = px(v)?,
        "flex-grow" => s.grow = number(v)?,
        "flex-shrink" => s.shrink = number(v)?,
        "display" if v == "flex" => {}
        "flex-direction" if matches!(v, "row" | "column") => s.row = v == "row",
        "align-items" if matches!(v, "start" | "end" | "center" | "stretch") => s.align = v.into(),
        "justify-content" if matches!(v, "start" | "end" | "center" | "space-between") => {
            s.justify = v.into()
        }
        "visibility" if matches!(v, "visible" | "hidden") => s.visible = v == "visible",
        "vertical-align" if matches!(v, "start" | "center" | "end") => s.vertical_align = v.into(),
        "text-align" if matches!(v, "start" | "end" | "center") => s.text_align = v.into(),
        "overflow" | "overflow-y" if matches!(v, "auto" | "scroll" | "hidden") => {
            s.scroll = v != "hidden"
        }
        "pointer-events" if matches!(v, "auto" | "none") => s.pointer = v == "auto",
        "opacity" => {
            s.opacity = number(v)?;
            if s.opacity > 1. {
                return Err("opacity exceeds one".into());
            }
        }
        "outline" => {
            let p: Vec<_> = v.split_whitespace().collect();
            let [width, "solid", c] = p.as_slice() else {
                return Err("expected outline width solid color".into());
            };
            s.outline = px(width)?;
            s.outline_color = color(c)?;
        }
        _ => return Err(format!("unsupported {k}: {v}")),
    }
    Ok(())
}
