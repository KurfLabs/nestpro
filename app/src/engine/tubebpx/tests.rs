use super::*;

pub(crate) const DEMO: &str = r#"<?xml version="1.0"?>
<Nesting><Version>4.5.13</Version><UseResult>1</UseResult><JobRepeat>1</JobRepeat>
<Sections count="1"><Section index="1">
<SecType>3</SecType><DimX>75</DimX><DimY>50</DimY><Thick>3</Thick><Thick2>0</Thick2><Radius>6</Radius><Material>Demo steel</Material>
<Tubes count="1"><Tube index="1"><Length>3000</Length><Count>4</Count></Tube></Tubes>
<Parts count="1"><Part index="1"><Name>C:\Demo\Drawings/DEMO-RAIL.bpf</Name><Length>960</Length><Count>4</Count>
<Instances count="1"><Instance index="1"><Count>4</Count></Instance></Instances></Part></Parts>
<Options><GripMargin>250</GripMargin><GripMargin_2>150</GripMargin_2><PartGap>5</PartGap><Kerf>0.15</Kerf>
<AllowCommonCut>0</AllowCommonCut><AllowRotation>1</AllowRotation><AllowInversion>0</AllowInversion></Options>
<Result><CompletePerc>100</CompletePerc><NestedTubes count="1"><NestedTube index="1">
<TubeIndex>1</TubeIndex><Repeat>2</Repeat><TotLength>3000</TotLength><FirstTrim>20</FirstTrim>
<PinceMargin>35</PinceMargin><Margin>150</Margin><TotGap>10</TotGap><TotGain>20</TotGain><CurrLength>885</CurrLength>
<NestedParts count="2"><NestedPart index="1">
<PartIndex>1</PartIndex><PartInstance>1</PartInstance><Length>960</Length><Gap>5</Gap><Gain>0</Gain><Offset>1980</Offset>
<Rot>0</Rot><Reverse>0</Reverse><Misplaced>0</Misplaced><Prototype>0</Prototype></NestedPart>
<NestedPart index="2"><PartIndex>1</PartIndex><PartInstance>1</PartInstance><Length>960</Length>
<Gap>5</Gap><Gain>20</Gain><Offset>1035</Offset><Rot>180</Rot><Reverse>0</Reverse>
<Misplaced>0</Misplaced><Prototype>0</Prototype></NestedPart></NestedParts>
</NestedTube></NestedTubes></Result></Section></Sections></Nesting>"#;

fn parse(xml: &str) -> Result<Review, String> {
    Review::parse("DEMO".into(), xml)
}

#[test]
fn order_and_repeated_layouts_balance_in_both_frames() {
    let review = parse(DEMO).unwrap();
    let s = &review.sections[0];
    let b = &review.patterns[0];
    assert_eq!((review.bars, review.pieces), (2, 4));
    assert_eq!(s.stock[0].used, 2);
    assert_eq!(s.parts[0].name, "DEMO-RAIL.bpf");
    assert_eq!(s.parts[0].placed, 4);
    assert!(!s.allow_common);
    assert_eq!(s.align_weld, None);
    assert_eq!((b.pieces[0].start, b.pieces[0].end), (60.0, 1020.0));
    assert_eq!((b.pieces[1].start, b.pieces[1].offset), (1005.0, 1035.0));
    assert_eq!(b.pieces[1].rotation, 180.0);
    assert_eq!((review.stock_length, review.leftover), (6000.0, 1770.0));
    assert!(parse(&DEMO.replace("<Length>960</Length><Count>", "<Length>960.0004</Length><Count>")).is_ok());
    let repeated = parse(&DEMO.replace("<JobRepeat>1", "<JobRepeat>2")).unwrap();
    assert_eq!((repeated.bars, repeated.pieces), (4, 8));
}

#[test]
fn reject_partial_results_and_disagreeing_independent_counts() {
    for (a, b, why) in [
        ("<Version>4.5.13", "<Version>5.0", "version"),
        ("<UseResult>1", "<UseResult>0", "saved result"),
        ("<CompletePerc>100", "<CompletePerc>90", "incomplete"),
        ("<Repeat>2", "<Repeat>3", "order"),
        ("<TubeIndex>1", "<TubeIndex>2", "TubeIndex"),
        ("<Count>4</Count></Tube>", "<Count>1</Count></Tube>", "Stock row"),
        ("<PartInstance>1", "<PartInstance>2", "PartInstance"),
        ("<NestedParts count=\"2\"", "<NestedParts count=\"3\"", "count"),
        ("<NestedPart index=\"2\"", "<NestedPart index=\"1\"", "number"),
        ("<Offset>1980", "<Offset>1981", "offset"),
        ("<Offset>1980", "<Offset>NaN", "Offset"),
        ("<Offset>1980", "<Offset>1980</Offset><Offset>1980", "duplicate"),
        ("<Rot>0", "<Rot>Inf", "Rot"),
        ("<Reverse>0", "<Reverse>1", "reversed"),
        ("<Gain>20", "<Gain>1500", "usable"),
        ("<Misplaced>0", "<Misplaced>1", "misplaced"),
        ("<TotLength>3000", "<TotLength>3001", "Stock length"),
        ("<TotGap>10", "<TotGap>11", "Gap total"),
        ("<TotGain>20", "<TotGain>25", "Gain total"),
        ("<CurrLength>885", "<CurrLength>905", "Free length"),
    ] {
        let err = parse(&DEMO.replacen(a, b, 1)).unwrap_err();
        assert!(err.contains(why), "{a} {err}");
    }
}

#[test]
fn saved_alignment_can_be_off_on_or_unrecorded() {
    for (value, expected) in [("0", false), ("1", true)] {
        let xml = DEMO.replace("</Options>", &format!("<AlignWeld>{value}</AlignWeld></Options>"));
        assert_eq!(parse(&xml).unwrap().sections[0].align_weld, Some(expected));
    }
    for tag in ["<AlignWeld>2</AlignWeld>", "<AlignWeld>0</AlignWeld><AlignWeld>1</AlignWeld>"] {
        let xml = DEMO.replace("</Options>", &format!("{tag}</Options>"));
        assert!(parse(&xml).unwrap_err().contains("AlignWeld"));
    }
}

pub(crate) fn counted() -> String {
    DEMO.replace("<JobRepeat>", "<IgnoreCounters>0</IgnoreCounters><JobRepeat>")
        .replace("</NestedTube>", "<DiffPartNum>1</DiffPartNum><ProtoNum>0</ProtoNum></NestedTube>")
        .replace("<Instances", "<Time>842</Time><Instances")
        .replace(
            "<Offset>1980",
            "<Left>2</Left><Time>842</Time><TrimPos>0</TrimPos><ScrapMode>0</ScrapMode><Offset>1980",
        )
        .replace(
            "<Offset>1035",
            "<Left>1</Left><Time>842</Time><TrimPos>960</TrimPos><ScrapMode>1</ScrapMode><Offset>1035",
        )
}
#[test]
fn counters_use_layout_rows_across_all_stock_sizes_and_repeats() {
    let demo = counted();
    let root = demo.split_once("<NestedTube index=\"1\">").unwrap();
    let (bar, tail) = root.1.split_once("</NestedTube>").unwrap();
    let more = bar.replace("<Left>2", "<Left>4").replace("<Left>1", "<Left>3");
    let xml = format!(
        "{}<NestedTube index=\"1\">{more}</NestedTube><NestedTube index=\"2\">{bar}</NestedTube>{tail}",
        root.0
    )
    .replace("<NestedTubes count=\"1\">", "<NestedTubes count=\"2\">")
    .replace("Count>4<", "Count>8<")
    .replace("<JobRepeat>1", "<JobRepeat>3");
    let review = parse(&xml).unwrap();
    review.accounting.require().unwrap();
    let a = &review.accounting;
    assert_eq!((review.pieces, review.bars, a.layouts, a.placements), (24, 12, 2, 4));
    assert_eq!((a.time_checks, a.turned, a.with_gain, a.axial_overlaps), (4, 2, 2, 2));
    assert_eq!((a.nonzero_trim_positions, a.nonzero_scrap_modes), (2, 2));
    assert_eq!(review.patterns[0].pieces[1].remaining_placements, 3);
    assert_eq!(review.patterns[1].pieces[1].remaining_placements, 1);
    for (from, to, bad) in [
        ("<Left>4", "<Left>8", "placement 1"),
        ("<DiffPartNum>1", "<DiffPartNum>2", "DiffPartNum"),
        ("<ProtoNum>0", "<ProtoNum>1", "prototype"),
        ("<Time>842", "<Time>849", "recorded time"),
        ("<Left>2", "<Left>3</Left><Left>2", "duplicate"),
        ("<TrimPos>0", "<TrimPos>NaN", "TrimPos"),
        ("<ScrapMode>0", "<ScrapMode>3.5", "ScrapMode"),
    ] {
        let e = parse(&xml.replacen(from, to, 1)).unwrap_err();
        assert!(e.contains(bad), "{e}");
    }
}
#[test]
fn ignored_or_missing_layout_counters_never_count_as_agreement() {
    let no = counted().replace("<IgnoreCounters>0", "<IgnoreCounters>1").replace("<Left>2", "<Left>9");
    let r = parse(&no).unwrap();
    assert_eq!(r.accounting.counters_checked, 0);
    assert_eq!(r.patterns[0].pieces[0].saved_remaining, Some(9));
    assert!(!r.patterns[0].pieces[0].counter_checked);
    assert!(r.accounting.require().is_err());
    assert!(parse(DEMO).unwrap().accounting.require().is_err());
    let x = parse(&counted().replace("<Left>1</Left>", "")).unwrap();
    assert_eq!(x.accounting.counters_checked, 1);
    assert!(x.accounting.require().is_err());
}
