//! Makes test pictures for the file-operation self-test: t1.jpg .. t6.jpg, each a different colour
//! with a big bar pattern (so turning is visible). Usage: cargo run --example make_test_jpegs -- <dir>
fn main() {
    let dir = std::env::args().nth(1).expect("output folder");
    std::fs::create_dir_all(&dir).unwrap();
    let colours = [[200, 60, 60], [60, 160, 80], [60, 90, 200], [220, 170, 40], [150, 70, 180], [40, 170, 170]];
    for (n, c) in colours.iter().enumerate() {
        let img = image::RgbImage::from_fn(1200, 800, |x, y| {
            let bar = (x / 100) as usize <= n; // n+1 bars from the left: shows which one, and turning
            let top = y < 120;
            if bar && !top { image::Rgb([255, 255, 255]) } else if top { image::Rgb([20, 20, 20]) } else { image::Rgb([c[0], c[1], c[2]]) }
        });
        img.save(format!("{dir}/t{}.jpg", n + 1)).unwrap();
    }
    println!("6 pictures in {dir}");
}
