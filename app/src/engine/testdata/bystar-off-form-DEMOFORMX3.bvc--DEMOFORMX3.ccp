<?xml version="1.0" encoding="utf-8"?>
<CuttingControlProgram MeasurementSystem="Metric" Thickness="3">
  <Technology />
  <ApplicationFlat PlanWidth="600" PlanHeight="500" SheetWidth="1000" SheetHeight="500" />
  <SubPrograms>
    <SubProgram Id="1" Name="1" PartNumber="1" PartWidth="200" PartHeight="100">
      <ControlCommands>
        <SetOperationMode Id="2" Value="2" />
        <SetSensingSensor Id="3" Value="On" />
        <SetToolCorrection Id="4" Value="Right" />
        <MoveLineTo Id="5" X="78.5" Y="8.5" />
        <BeginCutOut Id="6" Contour="Unknown" />
        <LineTo Id="7" X="78.5" Y="20.5" />
        <LineTo Id="8" X="84.5" Y="20.5" />
        <LineTo Id="9" X="86.5" Y="18.5" />
        <LineTo Id="10" X="86.5" Y="10.5" />
        <LineTo Id="11" X="84.5" Y="8.5" />
        <LineTo Id="12" X="78.5" Y="8.5" />
        <EndCutOut Id="13" />
        <SetToolCorrection Id="14" Value="None" />
        <SetToolCorrection Id="15" Value="Right" />
        <MoveLineTo Id="16" X="98.5" Y="8.5" />
        <BeginCutOut Id="17" Contour="Unknown" />
        <LineTo Id="18" X="90.5" Y="8.5" />
        <LineTo Id="19" X="90.5" Y="20.5" />
        <LineTo Id="20" X="98.5" Y="20.5" />
        <EndCutOut Id="21" />
        <SetToolCorrection Id="22" Value="None" />
        <SetToolCorrection Id="23" Value="Right" />
        <MoveLineTo Id="24" X="90.5" Y="14.5" />
        <BeginCutOut Id="25" Contour="Unknown" />
        <LineTo Id="26" X="96.5" Y="14.5" />
        <EndCutOut Id="27" />
        <SetToolCorrection Id="28" Value="None" />
        <SetToolCorrection Id="29" Value="Right" />
        <MoveLineTo Id="30" X="102.5" Y="8.5" />
        <BeginCutOut Id="31" Contour="Unknown" />
        <LineTo Id="32" X="102.5" Y="20.5" />
        <LineTo Id="33" X="106.5" Y="14.5" />
        <LineTo Id="34" X="110.5" Y="20.5" />
        <LineTo Id="35" X="110.5" Y="8.5" />
        <EndCutOut Id="36" />
        <SetToolCorrection Id="37" Value="None" />
        <SetToolCorrection Id="38" Value="Right" />
        <MoveLineTo Id="39" X="116.5" Y="8.5" />
        <BeginCutOut Id="40" Contour="Unknown" />
        <LineTo Id="41" X="114.5" Y="10.5" />
        <LineTo Id="42" X="114.5" Y="18.5" />
        <LineTo Id="43" X="116.5" Y="20.5" />
        <LineTo Id="44" X="120.5" Y="20.5" />
        <LineTo Id="45" X="122.5" Y="18.5" />
        <LineTo Id="46" X="122.5" Y="10.5" />
        <LineTo Id="47" X="120.5" Y="8.5" />
        <LineTo Id="48" X="116.5" Y="8.5" />
        <EndCutOut Id="49" />
        <SetToolCorrection Id="50" Value="None" />
        <SetOperationMode Id="51" Value="3" />
        <SetToolCorrection Id="52" Value="Left" />
        <MoveLineTo Id="53" X="40.5" Y="50.5" />
        <BeginLeadIn Id="54" />
        <SetPiercingMode Id="55" Value="Fine" />
        <ExecPiercing Id="56" />
        <LineTo Id="57" X="34.923224642" Y="49.005707546" />
        <ArcTo Id="58" X="33.428932188" Y="43.428932188" SweepAngle="120" />
        <EndLeadIn Id="59" />
        <BeginCutOut Id="60" Contour="Interior" />
        <ArcTo Id="61" X="31.839745962" Y="45.5" SweepAngle="345" />
        <LineTo Id="62" X="33.428932188" Y="43.428932188" />
        <BeginLeadOut Id="63" />
        <LineTo Id="64" X="33.825608858" Y="43.124551474" />
        <ArcTo Id="65" X="39.320985233" Y="44.894910713" SweepAngle="120" />
        <LineTo Id="66" X="40.372783575" Y="49.783031031" />
        <EndLeadOut Id="67" />
        <EndCutOut Id="68" />
        <SetToolCorrection Id="69" Value="None" />
        <SetToolCorrection Id="70" Value="Left" />
        <MoveLineTo Id="71" X="104.38343" Y="54.35735" />
        <BeginLeadIn Id="72" />
        <SetPiercingMode Id="73" Value="Fine" />
        <ExecPiercing Id="74" />
        <LineTo Id="75" X="100.25" Y="54.35735" />
        <ArcTo Id="76" X="100.25" Y="45.5" SweepAngle="180" />
        <EndLeadIn Id="77" />
        <BeginCutOut Id="78" Contour="Interior" />
        <LineTo Id="79" X="120.5" Y="45.5" />
        <ArcTo Id="80" X="120.5" Y="55.5" SweepAngle="180" />
        <LineTo Id="81" X="80.5" Y="55.5" />
        <ArcTo Id="82" X="80.5" Y="45.5" SweepAngle="180" />
        <LineTo Id="83" X="100.25" Y="45.5" />
        <BeginLeadOut Id="84" />
        <LineTo Id="85" X="100.75" Y="45.5" />
        <ArcTo Id="86" X="100.75" Y="54.41" SweepAngle="180" />
        <LineTo Id="87" X="96.7" Y="54.41" />
        <EndLeadOut Id="88" />
        <EndCutOut Id="89" />
        <SetToolCorrection Id="90" Value="None" />
        <SetToolCorrection Id="91" Value="Left" />
        <MoveLineTo Id="92" X="160.5" Y="50.5" />
        <BeginLeadIn Id="93" />
        <SetPiercingMode Id="94" Value="Fine" />
        <ExecPiercing Id="95" />
        <LineTo Id="96" X="154.923224642" Y="49.005707546" />
        <ArcTo Id="97" X="153.428932188" Y="43.428932188" SweepAngle="120" />
        <EndLeadIn Id="98" />
        <BeginCutOut Id="99" Contour="Interior" />
        <ArcTo Id="100" X="151.839745962" Y="45.5" SweepAngle="345" />
        <LineTo Id="101" X="153.428932188" Y="43.428932188" />
        <BeginLeadOut Id="102" />
        <LineTo Id="103" X="153.825608858" Y="43.124551474" />
        <ArcTo Id="104" X="159.320985233" Y="44.894910713" SweepAngle="120" />
        <LineTo Id="105" X="160.372783575" Y="49.783031031" />
        <EndLeadOut Id="106" />
        <EndCutOut Id="107" />
        <SetToolCorrection Id="108" Value="None" />
        <SetToolCorrection Id="109" Value="Right" />
        <MoveLineTo Id="110" X="-6.5" Y="0.5" />
        <BeginLeadIn Id="111" />
        <SetPiercingMode Id="112" Value="Fine" />
        <ExecPiercing Id="113" />
        <LineTo Id="114" X="0.5" Y="0.5" />
        <EndLeadIn Id="115" />
        <BeginCutOut Id="116" Contour="Exterior" />
        <LineTo Id="117" X="200.5" Y="0.5" />
        <LineTo Id="118" X="200.5" Y="100.5" />
        <LineTo Id="119" X="0.5" Y="100.5" />
        <LineTo Id="120" X="0.5" Y="0.5" />
        <BeginLeadOut Id="121" />
        <LineTo Id="122" X="0.5" Y="-4.5" />
        <EndLeadOut Id="123" />
        <EndCutOut Id="124" />
        <SetToolCorrection Id="125" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="126" Name="ResidualSheetCuts" PartWidth="0" PartHeight="500">
      <ControlCommands>
        <SetOperationMode Id="127" Value="0" />
        <SetToolCorrection Id="128" Value="None" />
        <SetSensingSensor Id="129" Value="Off" />
        <SetToolCorrection Id="130" Value="Right" />
        <MoveLineTo Id="131" X="600" Y="0" />
        <BeginCutOut Id="132" Contour="Exterior" />
        <SetPiercingMode Id="133" Value="Fine" />
        <ExecPiercing Id="134" />
        <LineTo Id="135" X="600" Y="500" />
        <SetSensingSensor Id="136" Value="Off" />
        <SetSensingSensor Id="137" Value="On" />
        <EndCutOut Id="138" />
        <ExecHighPositioning Id="139" />
        <SetToolCorrection Id="140" Value="None" />
      </ControlCommands>
    </SubProgram>
  </SubPrograms>
  <ControlCommands>
    <SetClamps Id="141" Value="Off" />
    <CallSubProgram Id="142" SubProgramName="1" X="12" Y="12" Rotation="0" />
    <CallSubProgram Id="143" SubProgramName="ResidualSheetCuts" X="0" Y="0" Rotation="0" />
  </ControlCommands>
</CuttingControlProgram>
