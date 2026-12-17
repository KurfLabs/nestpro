//! TU611–614. A single internal layout for the selected bar. Keep
//! only logical links to complete, checked program drafts. No paths.
use super::{Result, Review, link};
use crate::engine::tubebpx;
use std::fmt::Write;

const SIZE: &str = "The selected bar exceeds the 16 MiB layout limit. Review fewer pieces together.";
// TL412. Express lengths in millionths of a millimetre. Subtract
// the printed length and gap, so repeated copies do not accumulate
// a different remainder in the stored tail coordinates.
fn mm(v: f64) -> Result<i64> {
    if !(0.0..=1e9).contains(&v) {
        return Err("Check the bar dimensions and allowances.".into());
    }
    Ok((v * 1e6).round_ties_even() as i64)
}
fn printed(v: i64) -> String {
    format!("{}.{:06}", v / 1_000_000, v % 1_000_000)
}
fn bounded(s: &str) -> Result<()> {
    if s.len() > tubebpx::LIMIT as usize {
        return Err(SIZE.into());
    }
    Ok(())
}

pub(super) fn build(s: &Review) -> Result<String> {
    let config = s.settings.as_ref().ok_or("Select a saved bar layout.")?;
    let length = mm(s.stock_length.ok_or("Check the stock length.")?)?;
    let trim = mm(config.trim)?;
    let tail = mm(config.tail)?;
    let gap = mm(config.gap)?;
    if s.programs.is_empty() || s.placements.is_empty() {
        return Err("A bar needs at least one program and placement.".into());
    }
    let stock = &s.section;
    let code = super::super::drawing_section(stock)?;
    let material = s.grade.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let radius = if code == 1 { 0. } else { stock.corner_radius() };
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Nesting><Version>4.5.13</Version>\
                <JobRepeat>1</JobRepeat><UseResult>1</UseResult><IgnoreCounters>0</IgnoreCounters>\
                <SingleInstances>1</SingleInstances>\n",
    );
    write!(
        xml,
        "<Sections count=\"1\"><Section index=\"1\"><SecType>{code}</SecType><DimX>{:.6}</DimX>\
            <DimY>{:.6}</DimY><Thick>{:.6}</Thick><Thick2>0</Thick2><Radius>{radius:.6}</Radius>\
            <Material>{material}</Material>\n",
        stock.width, stock.height, stock.wall
    )
    .unwrap();
    writeln!(
        xml,
        "<Tubes count=\"1\"><Tube index=\"1\"><Length>{}</Length><Count>1</Count></Tube></Tubes><Parts count=\"{}\">",
        printed(length),
        s.programs.len()
    )
    .unwrap();
    let mut quantities = Vec::with_capacity(s.programs.len());
    let mut lengths = Vec::with_capacity(s.programs.len());
    for (i, p) in s.programs.iter().enumerate() {
        let key = link(i + 1, p)?;
        let n = p.copies;
        // TU833. Reserve a complete blank. Leave the trim, machine
        // reserves and gap alone, even on the first and last piece.
        let size = mm(p.reserved_length())?;
        quantities.push(n);
        lengths.push(size);
        writeln!(
            xml,
            "<Part index=\"{}\"><Length>{}</Length><Count>{n}</Count><Name>{key}</Name>\
                <Instances count=\"1\"><Instance index=\"1\"><Count>{n}</Count></Instance></Instances>\
                </Part>",
            i + 1,
            printed(size)
        )
        .unwrap();
        bounded(&xml)?;
    }
    // TU612. The trim and tail are the job's reserves. One bar.
    // Reversal is built into each turned program (TU773). Ask
    // for no second turn, extra front reserve or extra kerf.
    let common = u8::from(config.common || config.mitres == super::Mitres::Share);
    writeln!(
        xml,
        "</Parts><Options><GripMargin>{0}</GripMargin><GripMargin_2>{0}</GripMargin_2>\
            <PartGap>{1}</PartGap><Kerf>0</Kerf><AllowCommonCut>{common}</AllowCommonCut>\
            <AllowRotation>0</AllowRotation><AllowInversion>0</AllowInversion>\
            </Options>",
        printed(tail),
        printed(gap)
    )
    .unwrap();
    let mut rows = String::new();
    let mut pos = length - trim;
    let mut total_gap = 0i64;
    let mut total_gain = 0i64;
    for (i, q) in s.placements.iter().enumerate() {
        let k = q.program.checked_sub(1).filter(|k| *k < lengths.len()).ok_or("A placement has no local program.")?;
        let len = lengths[k];
        let left = quantities[k];
        quantities[k] = left.checked_sub(1).ok_or("A program occurs too many times on this bar.")?;
        let before = if i == 0 || q.shared { 0 } else { gap };
        let gain = mm(q.gain)?;
        if gain >= len
            || (i == 0 && gain != 0)
            || (q.gain > 0. && gain == 0)
            || (!q.shared && q.gain > 0. && before == 0)
        {
            return Err(format!("Check the printed gain, gap and length at placement {}.", i + 1));
        }
        pos -= len + before - gain;
        if pos < tail {
            return Err(format!(
                "Placement {} reaches the tail reserve at printed precision. Check the lengths and margin.",
                i + 1
            ));
        }
        total_gap += before;
        total_gain += gain;
        writeln!(
            rows,
            "<NestedPart index=\"{}\"><PartIndex>{}</PartIndex><PartInstance>1</PartInstance>\
                <Left>{left}</Left><Length>{}</Length><Offset>{}</Offset><Gap>{}</Gap><Gain>{}</Gain>\
                <Rot>0</Rot><Reverse>0</Reverse><Misplaced>0</Misplaced><Prototype>0</Prototype>\
                </NestedPart>",
            i + 1,
            k + 1,
            printed(len),
            printed(pos),
            printed(before),
            printed(gain)
        )
        .unwrap();
        bounded(&rows)?;
    }
    if quantities.iter().any(|n| *n != 0) {
        return Err("The layout is missing copies of a program.".into());
    }
    xml.push_str(
        "<Result><CompletePerc>100</CompletePerc><NestedTubes count=\"1\"><NestedTube index=\"1\">\
            <TubeIndex>1</TubeIndex><Repeat>1</Repeat>",
    );
    writeln!(
        xml,
        "<TotLength>{}</TotLength><CurrLength>{}</CurrLength><TotGain>{}</TotGain>\
            <TotGap>{}</TotGap><Margin>{}</Margin><FirstTrim>{}</FirstTrim><PinceMargin>0.000000</PinceMargin>\
            <DiffPartNum>{}</DiffPartNum><ProtoNum>0</ProtoNum>\
            <NestedParts count=\"{}\">",
        printed(length),
        printed(pos - tail),
        printed(total_gain),
        printed(total_gap),
        printed(tail),
        printed(trim),
        s.programs.len(),
        s.placements.len()
    )
    .unwrap();
    xml.push_str(&rows);
    xml.push_str("</NestedParts></NestedTube></NestedTubes></Result></Section></Sections></Nesting>");
    bounded(&xml)?;
    Ok(xml)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bar_numbers_keep_six_digits_and_reject_unusable_lengths() {
        assert_eq!(printed(mm(0.000001).unwrap()), "0.000001");
        assert_eq!(printed(mm(10.0123456).unwrap()), "10.012346");
        assert_eq!(printed(mm(960.).unwrap()), "960.000000");
        for v in [f64::NAN, -1., 1.0e10] {
            assert!(mm(v).is_err());
        }
    }
}
