pub fn blended(bottom: [f64; 4], top: [f64; 4]) -> [f64; 4] {
    let [over, under] = [top[3] / 255.0, bottom[3] / 255.0 * (1.0 - top[3] / 255.0)];
    let total = over + under;
    if top[3] == 0.0 {
        return bottom;
    }
    let mixed = |channel: usize| ((top[channel] * over * 65025.0 + bottom[channel] * under * 65025.0).round() / (total * 65025.0).round() + 1e-9).round();
    [mixed(0), mixed(1), mixed(2), (total * 255.0 + 1e-9).round()]
}
