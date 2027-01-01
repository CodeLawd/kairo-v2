use std::{fs, time::Instant};
use tinyasr::*;
fn main() {
    let mut m = Models::load(Files {
        asr: &fs::read("asr").unwrap(),
        vad: &fs::read("vad").unwrap(),
    })
    .unwrap();
    m.set_threads(1);
    let [file]: [String; 1] = std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .expect("provide one PCM clip");
    let data = fs::read(&file)
        .unwrap()
        .chunks_exact(2)
        .map(|x| i16::from_le_bytes([x[0], x[1]]) as f32 / 32768.)
        .chain(std::iter::repeat_n(0., 32000))
        .collect::<Vec<_>>();

    let mut s = Session::new(&m, "en", Default::default()).unwrap();

    s.set_context_phrases(
        &include_str!("terms").lines().collect::<Vec<_>>(),
        DEFAULT_CONTEXT_SCORE,
    );
    let mut elapsed = 0.;
    let mut max = 0f64;
    for (i, c) in data.chunks(320).chain(std::iter::once(&[][..])).enumerate() {
        let t = Instant::now();
        let events = if c.is_empty() { s.finish() } else { s.push(c) };
        let dt = t.elapsed().as_secs_f64() * 1000.;
        elapsed += dt;
        max = max.max(dt);
        for e in events {
            let (k, w) = match e {
                Event::Commit(w) => ("F", w),
                Event::Partial { mut open, tail } => {
                    let k = if tail.is_empty() { "O" } else { "I" };
                    open.extend(tail);
                    (k, open)
                }
                _ => continue,
            };
            let mut out = String::new();
            for a in w {
                if !out.is_empty() && !a.join {
                    out.push(' ')
                }
                out.push_str(&a.text)
            }
            if !out.is_empty() {
                println!("{file}\t1\t{}\t{k}\t{out}", (i + 1) * 20)
            }
        }
    }
    eprintln!("{file} 1 {} {elapsed} {max}", data.len() / 16);
}
