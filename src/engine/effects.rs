//! The effects of sounds and pictures with their options, and the filters that make them.

/// What the number of an option means.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    Percent,
    Hertz,
    Millis,
    /// Tenths of a second.
    Tenths,
    Times,
}

/// An option of an effect.
#[derive(PartialEq, Debug)]
pub struct Tune {
    pub name: &'static str,
    pub low: i32,
    pub high: i32,
    /// The value that a new effect has.
    pub usual: i32,
    pub unit: Unit,
}

#[derive(PartialEq, Debug)]
pub struct Effect {
    pub name: &'static str,
    pub tunes: &'static [Tune],
}

const fn tune(name: &'static str, low: i32, high: i32, usual: i32, unit: Unit) -> Tune {
    Tune { name, low, high, usual, unit }
}

const fn share(name: &'static str, usual: i32) -> Tune {
    tune(name, 0, 100, usual, Unit::Percent)
}

/// The effects of a sound.
pub const EFFECTS: &[Effect] = &[
    Effect { name: "None", tunes: &[] },
    Effect { name: "Phone", tunes: &[tune("Low end", 100, 1200, 400, Unit::Hertz), tune("High end", 1500, 10000, 3000, Unit::Hertz), share("Distortion", 0)] },
    Effect { name: "Radio", tunes: &[tune("Low end", 60, 1200, 250, Unit::Hertz), tune("High end", 1500, 14000, 5000, Unit::Hertz), share("Pressure", 70)] },
    Effect { name: "Muffled", tunes: &[tune("Highest tone", 120, 4000, 500, Unit::Hertz), share("Strength", 100)] },
    Effect { name: "Echo", tunes: &[tune("Delay", 50, 1500, 320, Unit::Millis), share("Strength", 42), tune("Repeats", 1, 8, 2, Unit::Times)] },
    Effect { name: "Hall", tunes: &[share("Size", 40), share("Strength", 40)] },
    Effect { name: "Robot", tunes: &[tune("Voice tone", 60, 400, 180, Unit::Hertz), share("Strength", 100)] },
    Effect { name: "Rotate", tunes: &[tune("One round", 5, 200, 60, Unit::Tenths), share("Strength", 80)] },
];

/// The effects of a picture. Their strength follows the height of the frame, so that a small preview looks the same.
pub const LOOKS: &[Effect] = &[
    Effect { name: "None", tunes: &[] },
    Effect { name: "Blur", tunes: &[share("Strength", 30)] },
    Effect { name: "Glow", tunes: &[share("Strength", 60), share("Size", 40)] },
    Effect { name: "Vignette", tunes: &[share("Strength", 50)] },
    Effect { name: "Grain", tunes: &[share("Strength", 35), share("Color", 0)] },
    Effect { name: "Old film", tunes: &[share("Brown", 70), share("Grain", 35), share("Flicker", 40)] },
    Effect { name: "VHS", tunes: &[share("Color shift", 40), share("Lines", 40), share("Noise", 30)] },
    Effect { name: "Pixels", tunes: &[share("Size", 30)] },
    Effect { name: "Shake", tunes: &[share("Strength", 35), share("Speed", 50)] },
];

impl Tune {
    /// The name of the option on the command line.
    fn key(&self) -> String {
        self.name.to_lowercase().replace(' ', "-")
    }

    /// Low tones and short times get more room on the slider.
    fn log(&self) -> bool {
        !matches!(self.unit, Unit::Percent | Unit::Times)
    }

    /// Where a value is on the slider, from 0 to 1.
    pub fn part(&self, value: f32) -> f32 {
        let (low, high) = (self.low as f32, self.high as f32);
        let part = if self.log() { (value.max(1.0) / low).ln() / (high / low).ln() } else { (value - low) / (high - low) };
        part.clamp(0.0, 1.0)
    }

    /// The value at a place on the slider.
    pub fn at(&self, part: f32) -> i32 {
        let (low, high, part) = (self.low as f32, self.high as f32, part.clamp(0.0, 1.0));
        self.near(if self.log() { low * (high / low).powf(part) } else { low + part * (high - low) })
    }

    /// The nearest round value.
    pub fn near(&self, value: f32) -> i32 {
        let step = match self.unit {
            Unit::Hertz | Unit::Millis if value >= 1000.0 => 100.0,
            Unit::Hertz | Unit::Millis => 10.0,
            _ => 1.0,
        };
        ((value / step).round() * step).clamp(self.low as f32, self.high as f32) as i32
    }

    /// The value as the user reads it.
    pub fn text(&self, value: i32) -> String {
        match self.unit {
            Unit::Percent => format!("{value}%"),
            Unit::Hertz => format!("{value} Hz"),
            Unit::Millis => format!("{value} ms"),
            Unit::Tenths => format!("{} s", value as f32 / 10.0),
            Unit::Times => value.to_string(),
        }
    }

    /// The number that the user types stands for this many steps of the value.
    pub fn scale(&self) -> f32 {
        if self.unit == Unit::Tenths { 10.0 } else { 1.0 }
    }
}

/// An effect with the values of its options.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Chosen {
    /// Its place in the list. The first one changes nothing.
    pub kind: usize,
    pub tune: [i32; 3],
}

impl Chosen {
    pub fn of(list: &[Effect], kind: usize) -> Chosen {
        let kind = kind.min(list.len() - 1);
        let mut tune = [0; 3];
        list[kind].tunes.iter().zip(&mut tune).for_each(|(t, v)| *v = t.usual);
        Chosen { kind, tune }
    }

    pub fn named(list: &[Effect], name: &str) -> Option<Chosen> {
        let name = name.replace('-', " ");
        Some(Chosen::of(list, list.iter().position(|e| e.name.eq_ignore_ascii_case(&name))?))
    }

    /// Sets an option by its name. Returns false if the effect does not have it.
    pub fn set(&mut self, list: &[Effect], key: &str, value: f64) -> bool {
        let Some(i) = list[self.kind].tunes.iter().position(|t| t.key() == key) else { return false };
        let one = &list[self.kind].tunes[i];
        self.tune[i] = ((value * one.scale() as f64).round() as i32).clamp(one.low, one.high);
        true
    }

    /// Reads an effect with its options, such as "vhs,lines=20".
    pub fn read(list: &[Effect], text: &str) -> Option<Chosen> {
        let mut parts = text.split(',').map(str::trim);
        let mut one = Chosen::named(list, parts.next()?)?;
        parts.all(|p| p.split_once('=').is_some_and(|(k, v)| v.parse().is_ok_and(|v| one.set(list, k, v)))).then_some(one)
    }
}

/// The filters for an effect of a sound, each with a comma behind it. The sound starts `at` seconds late.
pub fn sound(effect: Chosen, rate: u32, at: f64) -> String {
    let Some(kind) = EFFECTS.get(effect.kind) else { return String::new() };
    let [a, b, c] = effect.tune.map(|v| v as f64);
    // No filter may work above what the samples can hold.
    let hertz = |wish: f64| wish.min(rate as f64 * 0.42);
    match kind.name {
        "Phone" => {
            let band = format!("highpass=f={a:.0},highpass=f={a:.0},lowpass=f={0:.0},lowpass=f={0:.0},volume=5dB,", hertz(b));
            // A sound that is too loud for its curve gets the harmonics of a bad speaker.
            if c > 0.0 { band + &format!("volume={:.1}dB,asoftclip=type=tanh,volume={:.1}dB,", c * 0.3, -c * 0.12) } else { band }
        }
        "Radio" => {
            let k = c / 100.0;
            format!("highpass=f={a:.0},lowpass=f={:.0},acompressor=threshold=0.05:ratio={:.2}:attack=5:release=80:makeup={:.2},", hertz(b), 1.0 + 10.0 * k, 1.0 + 4.3 * k)
        }
        "Muffled" => {
            let mix = b / 100.0;
            format!("lowpass=f={:.0}:mix={mix:.2},lowpass=f={:.0}:mix={mix:.2},volume={:.1}dB,", hertz(a), hertz(a * 1.8), 3.0 * mix)
        }
        "Echo" if b > 0.0 => {
            let list = |f: &dyn Fn(i32) -> String| (1..=effect.tune[2].clamp(1, 8)).map(f).collect::<Vec<_>>().join("|");
            format!("aecho=1:0.9:{}:{},", list(&|i| format!("{:.0}", a * i as f64)), list(&|i| format!("{:.3}", (b / 100.0).powi(i).clamp(0.001, 0.98))))
        }
        "Hall" if b > 0.0 => {
            // The times between them have no common divisor, so that no tone stands out.
            const BACK: [f64; 9] = [23.0, 43.0, 71.0, 113.0, 167.0, 229.0, 307.0, 401.0, 503.0];
            let wide = 0.3 + a / 100.0 * 1.75;
            let decay = |i: usize| (b / 100.0 * 0.85 * 0.86f64.powi(i as i32)).clamp(0.001, 0.98);
            let sum: f64 = (0..BACK.len()).map(decay).sum();
            let list = |f: &dyn Fn(usize) -> String| (0..BACK.len()).map(f).collect::<Vec<_>>().join("|");
            format!("aecho=0.9:{:.3}:{}:{},", 0.85 / (sum / 2.0).max(1.0), list(&|i| format!("{:.0}", BACK[i] * wide)), list(&|i| format!("{:.3}", decay(i))))
        }
        "Robot" if b > 0.0 => {
            // Each window starts without its phase, so the windows in a second are the tone of the voice.
            let window = (1024.0 * rate as f64 / 48000.0).log2().round().exp2();
            let overlap = (1.0 - rate as f64 / a.max(1.0) / window).clamp(0.05, 0.95);
            let k = b / 100.0;
            format!("afftfilt=real='hypot(re,im)*{k:.2}+re*{0:.2}':imag='im*{0:.2}':win_size={window:.0}:overlap={overlap:.4},", 1.0 - k)
        }
        "Rotate" if b > 0.0 => {
            let long = a.max(1.0) / 10.0;
            let turn = |add: f64| (at / long + add).fract();
            format!("aformat=channel_layouts=stereo,apulsator=mode=sine:hz={:.4}:amount={:.2}:offset_l={:.4}:offset_r={:.4},", 1.0 / long, b / 100.0, turn(0.0), turn(0.5))
        }
        _ => String::new(),
    }
}

/// True if this effect needs a left and a right side.
pub fn wide(effect: Chosen) -> bool {
    EFFECTS.get(effect.kind).is_some_and(|e| e.name == "Rotate")
}

/// The filters for an effect of a picture, or nothing. `tag` makes the names inside the graph unique, and the
/// picture starts `at` seconds late.
pub fn look(effect: Chosen, (w, h): (u32, u32), at: f64, tag: &str) -> Option<String> {
    let kind = LOOKS.get(effect.kind)?;
    let [a, b, c] = effect.tune.map(|v| v as f64 / 100.0);
    let high = h as f64;
    let noise = |k: f64, color: f64| {
        let f = |k: f64| (k * 60.0).round();
        if f(k) < 1.0 { String::new() } else { format!("noise=c0s={}:c0f=t+u:c1s={1}:c1f=t+u:c2s={1}:c2f=t+u,", f(k), f(k * color)) }
    };
    let made = match kind.name {
        "Blur" => format!("gblur=sigma={:.2}", high * 0.04 * a),
        "Glow" => {
            // Only the bright parts shine.
            let light = "lutyuv=y='clip((val-0.3*maxval)*1.45,0,maxval)'";
            format!("split[{tag}a][{tag}b];[{tag}b]{light},gblur=sigma={:.2}[{tag}c];[{tag}a][{tag}c]blend=c0_mode=screen:c0_opacity={a:.2}:c1_mode=normal:c2_mode=normal", high * (0.004 + 0.05 * b))
        }
        "Vignette" => format!("vignette=angle={:.3}", 0.15 + 1.1 * a),
        "Grain" => noise(a, b),
        "Old film" => {
            let (gone, middle) = (1.0 - a, "maxval*0.502");
            let color = format!("lutyuv=u='(val-{middle})*{gone:.2}+{middle}-maxval*{:.3}':v='(val-{middle})*{gone:.2}+{middle}+maxval*{:.3}',", 0.075 * a, 0.055 * a);
            let t = format!("(t+{at:.3})");
            let light = format!("eq=contrast=1.08:brightness='{:.3}*(sin({t}*47)+sin({t}*31.3)+sin({t}*12.7))/3':eval=frame,", 0.09 * c);
            format!("{color}{light}{}vignette=angle=0.55", noise(b, 0.0))
        }
        "VHS" => {
            let shift = (high * 0.02 * a).round();
            let line = (h / 120).max(3);
            let lines = if b > 0.0 { format!("drawgrid=x=0:y=0:w=0:h={line}:t={}:c=black@{:.2},", (line / 3).max(1), 0.6 * b) } else { String::new() };
            // A tape keeps less of the details from side to side.
            format!("gblur=sigma={:.2}:sigmaV=0.01,chromashift=cbh={shift}:crh=-{shift}:edge=smear,hue=s=1.25,{lines}{}", high * 0.0016, noise(c, 0.7))
        }
        "Pixels" => {
            let size = ((high * 0.1 * a / 2.0).round() * 2.0).max(2.0);
            format!("pixelize=w={size}:h={size}")
        }
        "Shake" => {
            let far = (high * 0.06 * a).max(1.0);
            let even = |v: f64| (v / 2.0).ceil() * 2.0;
            let fast = 1.0 + 9.0 * b;
            let t = format!("(t+{at:.3})");
            let way = |f: f64, g: f64| format!("{far:.2}*(1+(sin({t}*{:.3})+0.6*sin({t}*{:.3}+1))/1.6)", fast * f, fast * g);
            let (more, up) = (even(w as f64 + 2.0 * far * w as f64 / high), even(high + 2.0 * far));
            format!("scale={more}:{up},crop={w}:{h}:'{}':'{}'", way(2.0, 3.7), way(2.6, 3.1))
        }
        _ => return None,
    };
    let made = made.trim_end_matches(',');
    (!made.is_empty()).then(|| made.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_have_names_and_limits() {
        for list in [EFFECTS, LOOKS] {
            for (i, e) in list.iter().enumerate() {
                let one = Chosen::of(list, i);
                assert_eq!(Chosen::named(list, &e.name.to_lowercase()), Some(one));
                for (t, v) in e.tunes.iter().zip(one.tune) {
                    assert!(t.low <= v && v <= t.high && t.low < t.high, "{}", t.name);
                    // A slider that stays where it is keeps its value.
                    assert!((t.at(t.part(v as f32)) - v).abs() <= v / 20, "{} {}", e.name, t.name);
                }
            }
        }
        let vhs = Chosen::read(LOOKS, "vhs,lines=20,color-shift=900").unwrap();
        assert_eq!((LOOKS[vhs.kind].name, vhs.tune), ("VHS", [100, 20, 30]));
        assert_eq!(Chosen::read(LOOKS, "vhs,delay=2"), None);
        // One round of 2.5 seconds.
        assert_eq!(Chosen::read(EFFECTS, "rotate,one-round=2.5").unwrap().tune[0], 25);
    }

    #[test]
    fn an_effect_without_strength_changes_nothing() {
        for name in ["Echo", "Hall", "Robot", "Rotate"] {
            let mut one = Chosen::named(EFFECTS, name).unwrap();
            assert!(sound(one, 48000, 0.0).ends_with(','));
            one.tune[1] = 0;
            assert_eq!(sound(one, 48000, 0.0), "");
        }
        assert_eq!(sound(Chosen::default(), 48000, 0.0), "");
        assert_eq!(look(Chosen::default(), (640, 360), 0.0, ""), None);
    }
}
