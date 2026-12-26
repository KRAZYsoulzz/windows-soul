//! The calculator, unit/base converter, and colour preview inside Start search:
//! `2*(3+4)`, `sqrt(2)`, `15% of 80`, `72f to c`, `320ft to m`, `255 to hex`, `#7aa2f7`.
use crate::color::{rgb, Color};

/// Rich evaluation output for Start search & the converter widget.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub value: String,
    pub detail: String,
    pub copy: String,
    pub color: Option<Color>,
}

/// Evaluate math, unit conversions, number bases, or colour literals.
pub fn evaluate(src: &str) -> Option<Answer> {
    let q = src.trim();
    if q.is_empty() {
        return None;
    }
    if let Some(a) = color_eval(q) {
        return Some(a);
    }
    if let Some(a) = base_eval(q) {
        return Some(a);
    }
    if let Some(a) = unit_eval(q) {
        return Some(a);
    }
    let v = eval(q)?;
    let s = show(v);
    Some(Answer { copy: s.replace(' ', ""), value: s, detail: q.to_string(), color: None })
}

fn color_eval(q: &str) -> Option<Answer> {
    let col = if q.starts_with('#') && q.len() == 7 {
        Color::parse(q)
    } else if let Some(inner) = q.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<u8> = inner.split(',').filter_map(|p| p.trim().parse::<u8>().ok()).collect();
        (parts.len() == 3).then(|| rgb(((parts[0] as u32) << 16) | ((parts[1] as u32) << 8) | parts[2] as u32))
    } else {
        None
    }?;
    let hex = col.hex().to_uppercase();
    let (r, g, b) = ((col.r * 255.0).round() as u8, (col.g * 255.0).round() as u8, (col.b * 255.0).round() as u8);
    let (h, s, l) = col.hsl();
    Some(Answer {
        value: hex.clone(),
        detail: format!("rgb({r}, {g}, {b}) · hsl({:.0}°, {:.0}%, {:.0}%)", h, s * 100.0, l * 100.0),
        copy: hex,
        color: Some(col),
    })
}

fn base_eval(q: &str) -> Option<Answer> {
    let low = q.to_ascii_lowercase();
    let (lhs, rhs) = low.split_once(" to ").or_else(|| low.split_once(" in "))?;
    let (lhs, rhs) = (lhs.trim(), rhs.trim());
    let n: i64 = if let Some(h) = lhs.strip_prefix("0x") {
        i64::from_str_radix(h, 16).ok()?
    } else if let Some(b) = lhs.strip_prefix("0b") {
        i64::from_str_radix(b, 2).ok()?
    } else if let Some(o) = lhs.strip_prefix("0o") {
        i64::from_str_radix(o, 8).ok()?
    } else {
        lhs.parse::<i64>().ok()?
    };
    let (val, label) = match rhs {
        "hex" | "hexadecimal" => (format!("0x{:X}", n), "Hexadecimal"),
        "bin" | "binary" => (format!("0b{:b}", n), "Binary"),
        "oct" | "octal" => (format!("0o{:o}", n), "Octal"),
        "dec" | "decimal" => (format!("{n}"), "Decimal"),
        _ => return None,
    };
    Some(Answer { copy: val.clone(), value: val, detail: format!("{lhs} → {label}"), color: None })
}

fn unit_eval(q: &str) -> Option<Answer> {
    let low = q.to_ascii_lowercase();
    let (lhs, rhs) = low.split_once(" to ").or_else(|| low.split_once(" in "))?;
    let (lhs, to) = (lhs.trim(), rhs.trim());
    // Split numeric prefix from unit suffix (handles `72f`, `72 f`, `320.5 ft`, `-10c`).
    let split = lhs.char_indices().find(|(i, c)| !c.is_ascii_digit() && *c != '.' && !(*i == 0 && (*c == '-' || *c == '+'))).map(|(i, _)| i)?;
    let num: f64 = lhs[..split].trim().parse().ok()?;
    let from = lhs[split..].trim();
    if from.is_empty() || to.is_empty() {
        return None;
    }
    let (res, out_unit) = convert_units(num, from, to)?;
    let rounded = if res.abs() >= 1000.0 {
        format!("{res:.1}")
    } else if (res - res.round()).abs() < 1e-4 {
        format!("{:.0}", res.round())
    } else {
        format!("{res:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let value = format!("{rounded} {out_unit}");
    Some(Answer { copy: value.clone(), value, detail: format!("{num} {from} → {out_unit}"), color: None })
}

fn convert_units(v: f64, from: &str, to: &str) -> Option<(f64, &'static str)> {
    // Temperature
    let temp = |u: &str| match u {
        "c" | "°c" | "celsius" => Some('c'),
        "f" | "°f" | "fahrenheit" => Some('f'),
        "k" | "kelvin" => Some('k'),
        _ => None,
    };
    if let (Some(a), Some(b)) = (temp(from), temp(to)) {
        let c = match a {
            'c' => v,
            'f' => (v - 32.0) * 5.0 / 9.0,
            _ => v - 273.15,
        };
        return Some(match b {
            'c' => (c, "°C"),
            'f' => (c * 9.0 / 5.0 + 32.0, "°F"),
            _ => (c + 273.15, "K"),
        });
    }
    // Linear factor tables: (aliases, to_base_multiplier, canonical_symbol)
    const FAMILIES: &[&[(&[&str], f64, &str)]] = &[
        // Length (base: meters)
        &[
            (&["mm", "millimeter", "millimeters"], 0.001, "mm"),
            (&["cm", "centimeter", "centimeters"], 0.01, "cm"),
            (&["m", "meter", "meters"], 1.0, "m"),
            (&["km", "kilometer", "kilometers"], 1000.0, "km"),
            (&["in", "inch", "inches"], 0.0254, "in"),
            (&["ft", "foot", "feet"], 0.3048, "ft"),
            (&["yd", "yard", "yards"], 0.9144, "yd"),
            (&["mi", "mile", "miles"], 1609.344, "mi"),
        ],
        // Speed (base: m/s)
        &[
            (&["m/s", "mps"], 1.0, "m/s"),
            (&["kmh", "km/h", "kph"], 1.0 / 3.6, "km/h"),
            (&["mph"], 0.44704, "mph"),
            (&["kt", "kts", "knot", "knots"], 0.514444, "kt"),
        ],
        // Weight (base: grams)
        &[
            (&["mg"], 0.001, "mg"),
            (&["g", "gram", "grams"], 1.0, "g"),
            (&["kg", "kilogram", "kilograms"], 1000.0, "kg"),
            (&["oz", "ounce", "ounces"], 28.349523, "oz"),
            (&["lb", "lbs", "pound", "pounds"], 453.59237, "lb"),
        ],
        // Volume (base: ml)
        &[
            (&["ml", "milliliter", "milliliters"], 1.0, "ml"),
            (&["l", "liter", "liters"], 1000.0, "L"),
            (&["tsp", "teaspoon", "teaspoons"], 4.92892, "tsp"),
            (&["tbsp", "tablespoon", "tablespoons"], 14.7868, "tbsp"),
            (&["floz", "fl oz"], 29.5735, "fl oz"),
            (&["cup", "cups"], 236.588, "cups"),
            (&["pt", "pint", "pints"], 473.176, "pt"),
            (&["qt", "quart", "quarts"], 946.353, "qt"),
            (&["gal", "gallon", "gallons"], 3785.41, "gal"),
        ],
        // Data (base: bytes, binary 1024)
        &[
            (&["b", "byte", "bytes"], 1.0, "B"),
            (&["kb", "kib"], 1024.0, "KB"),
            (&["mb", "mib"], 1048576.0, "MB"),
            (&["gb", "gib"], 1073741824.0, "GB"),
            (&["tb", "tib"], 1099511627776.0, "TB"),
        ],
    ];
    for fam in FAMILIES {
        let a = fam.iter().find(|(keys, _, _)| keys.contains(&from));
        let b = fam.iter().find(|(keys, _, _)| keys.contains(&to));
        if let (Some((_, fa, _)), Some((_, fb, sym))) = (a, b) {
            return Some((v * fa / fb, *sym));
        }
    }
    None
}

pub fn eval(src: &str) -> Option<f64> {
    let s = src.trim().trim_end_matches('=').replace(',', ".").replace('×', "*").replace('÷', "/").replace(" of ", "*").replace(" z ", "*");
    if !s.chars().any(|c| c.is_ascii_digit()) && !s.contains("pi") {
        return None;
    }
    // A bare number is not a calculation.
    if s.parse::<f64>().is_ok() {
        return None;
    }
    let mut p = P { c: s.chars().filter(|c| !c.is_whitespace()).collect(), i: 0, depth: 0 };
    let v = p.sum()?;
    (p.i == p.c.len() && v.is_finite()).then_some(v)
}

pub fn show(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

struct P {
    c: Vec<char>,
    i: usize,
    depth: u32,
}

impl P {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        let ok = self.peek() == Some(c);
        self.i += ok as usize;
        ok
    }
    fn sum(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let mut v = self.product()?;
        loop {
            if self.eat('+') {
                v += self.product()?
            } else if self.eat('-') {
                v -= self.product()?
            } else {
                self.depth -= 1;
                return Some(v);
            }
        }
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v *= self.unary()?
            } else if self.eat('/') {
                v /= self.unary()?
            } else if self.peek() == Some('(') {
                v *= self.unary()?
            } else {
                return Some(v);
            }
        }
    }
    fn unary(&mut self) -> Option<f64> {
        let mut neg = false;
        while let Some(c @ ('-' | '+')) = self.peek() {
            neg ^= c == '-';
            self.i += 1;
        }
        let v = self.power()?;
        Some(if neg { -v } else { v })
    }
    fn power(&mut self) -> Option<f64> {
        let mut b = self.atom()?;
        while self.eat('%') {
            b /= 100.0;
        }
        if self.eat('^') {
            self.depth += 1;
            if self.depth > 64 {
                return None;
            }
            b = b.powf(self.unary()?);
            self.depth -= 1;
        }
        Some(b)
    }
    fn atom(&mut self) -> Option<f64> {
        if self.eat('(') {
            let v = self.sum()?;
            return self.eat(')').then_some(v);
        }
        let s = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            self.i += 1;
        }
        if self.i > s {
            return self.c[s..self.i].iter().collect::<String>().parse().ok();
        }
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        let name: String = self.c[s..self.i].iter().collect();
        match name.as_str() {
            "pi" => return Some(std::f64::consts::PI),
            "e" => return Some(std::f64::consts::E),
            _ => {}
        }
        if !self.eat('(') {
            return None;
        }
        let v = self.sum()?;
        if !self.eat(')') {
            return None;
        }
        Some(match name.as_str() {
            "sqrt" => v.sqrt(),
            "sin" => v.sin(),
            "cos" => v.cos(),
            "tan" => v.tan(),
            "ln" => v.ln(),
            "log" => v.log10(),
            "abs" => v.abs(),
            "round" => v.round(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn works() {
        let ok = |s: &str, v: &str| assert_eq!(eval(s).map(show).as_deref(), Some(v), "{s}");
        ok("2*(3+4)", "14");
        ok("2+3*4-1", "13");
        ok("-2^2", "-4");
        ok("15% of 80", "12");
        ok("1,5 * 2", "3");
        ok("0.1+0.2", "0.3");
        ok("sqrt(2)*10", "14.1421356237");
        ok("2(3)", "6");
        for bad in ["42", "disc", "3+", "1/0", "c++", "2026-", "x64"] {
            assert_eq!(eval(bad), None, "{bad}");
        }
        assert_eq!(eval(&"(".repeat(100_000)), None);
        assert_eq!(eval(&"2^".repeat(100_000)), None);
        ok("2^3^2", "512");
    }
    #[test]
    fn converts_units_bases_and_colors() {
        assert_eq!(evaluate("32f to c").unwrap().value, "0 °C");
        assert_eq!(evaluate("100 c in f").unwrap().value, "212 °F");
        assert_eq!(evaluate("100ft to m").unwrap().value, "30.48 m");
        assert_eq!(evaluate("1024 mb to gb").unwrap().value, "1 GB");
        assert_eq!(evaluate("255 to hex").unwrap().value, "0xFF");
        assert_eq!(evaluate("0xff to dec").unwrap().value, "255");
        assert_eq!(evaluate("42 to bin").unwrap().value, "0b101010");
        let c = evaluate("#7aa2f7").unwrap();
        assert_eq!(c.value, "#7AA2F7");
        assert!(c.color.is_some());
        assert!(evaluate("rgb(255, 0, 128)").unwrap().color.is_some());
    }
}
