<?xml version="1.0" encoding="utf-8"?>
<CuttingControlProgram MeasurementSystem="Metric" Thickness="3">
  <Technology />
  <ApplicationFlat PlanWidth="800" PlanHeight="400.5" SheetWidth="1000" SheetHeight="500" />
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
    <SubProgram Id="126" Name="2" PartNumber="2" PartWidth="200" PartHeight="100">
      <ControlCommands>
        <SetOperationMode Id="127" Value="3" />
        <SetToolCorrection Id="128" Value="Left" />
        <MoveLineTo Id="129" X="50" Y="49.5" />
        <BeginCutOut Id="130" Contour="Interior" />
        <ArcTo Id="131" X="49.659258263" Y="46.911809549" SweepAngle="345" />
        <LineTo Id="132" X="50" Y="49.5" />
        <EndCutOut Id="133" />
        <SetToolCorrection Id="134" Value="None" />
        <SetToolCorrection Id="135" Value="Left" />
        <MoveLineTo Id="136" X="80" Y="44.5" />
        <BeginCutOut Id="137" Contour="Interior" />
        <LineTo Id="138" X="120" Y="44.5" />
        <ArcTo Id="139" X="120" Y="54.5" SweepAngle="180" />
        <LineTo Id="140" X="80" Y="54.5" />
        <ArcTo Id="141" X="80" Y="44.5" SweepAngle="180" />
        <EndCutOut Id="142" />
        <SetToolCorrection Id="143" Value="None" />
        <SetToolCorrection Id="144" Value="Left" />
        <MoveLineTo Id="145" X="170" Y="49.5" />
        <BeginCutOut Id="146" Contour="Interior" />
        <ArcTo Id="147" X="169.659258263" Y="46.911809549" SweepAngle="345" />
        <LineTo Id="148" X="170" Y="49.5" />
        <EndCutOut Id="149" />
        <SetToolCorrection Id="150" Value="None" />
        <SetToolCorrection Id="151" Value="Right" />
        <MoveLineTo Id="152" X="0" Y="-0.5" />
        <BeginCutOut Id="153" Contour="Exterior" />
        <LineTo Id="154" X="200" Y="-0.5" />
        <LineTo Id="155" X="200" Y="99.5" />
        <LineTo Id="156" X="0" Y="99.5" />
        <LineTo Id="157" X="0" Y="-0.5" />
        <EndCutOut Id="158" />
        <SetToolCorrection Id="159" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="160" Name="3" PartNumber="3" PartWidth="200" PartHeight="100">
      <ControlCommands>
        <SetOperationMode Id="161" Value="3" />
        <SetToolCorrection Id="162" Value="Left" />
        <MoveLineTo Id="163" X="160" Y="49.5" />
        <BeginLeadIn Id="164" />
        <SetPiercingMode Id="165" Value="Fine" />
        <ExecPiercing Id="166" />
        <LineTo Id="167" X="165.576775358" Y="50.994292454" />
        <ArcTo Id="168" X="167.071067812" Y="56.571067812" SweepAngle="120" />
        <EndLeadIn Id="169" />
        <BeginCutOut Id="170" Contour="Interior" />
        <ArcTo Id="171" X="168.660254038" Y="54.5" SweepAngle="345" />
        <LineTo Id="172" X="167.071067812" Y="56.571067812" />
        <BeginLeadOut Id="173" />
        <LineTo Id="174" X="166.674391142" Y="56.875448526" />
        <ArcTo Id="175" X="161.179014767" Y="55.105089287" SweepAngle="120" />
        <LineTo Id="176" X="160.127216425" Y="50.216968969" />
        <EndLeadOut Id="177" />
        <EndCutOut Id="178" />
        <SetToolCorrection Id="179" Value="None" />
        <SetToolCorrection Id="180" Value="Left" />
        <MoveLineTo Id="181" X="96.11657" Y="45.64265" />
        <BeginLeadIn Id="182" />
        <SetPiercingMode Id="183" Value="Fine" />
        <ExecPiercing Id="184" />
        <LineTo Id="185" X="100.25" Y="45.64265" />
        <ArcTo Id="186" X="100.25" Y="54.5" SweepAngle="180" />
        <EndLeadIn Id="187" />
        <BeginCutOut Id="188" Contour="Interior" />
        <LineTo Id="189" X="80" Y="54.5" />
        <ArcTo Id="190" X="80" Y="44.5" SweepAngle="180" />
        <LineTo Id="191" X="120" Y="44.5" />
        <ArcTo Id="192" X="120" Y="54.5" SweepAngle="180" />
        <LineTo Id="193" X="100.25" Y="54.5" />
        <BeginLeadOut Id="194" />
        <LineTo Id="195" X="99.75" Y="54.5" />
        <ArcTo Id="196" X="99.75" Y="45.59" SweepAngle="180" />
        <LineTo Id="197" X="103.8" Y="45.59" />
        <EndLeadOut Id="198" />
        <EndCutOut Id="199" />
        <SetToolCorrection Id="200" Value="None" />
        <SetToolCorrection Id="201" Value="Left" />
        <MoveLineTo Id="202" X="40" Y="49.5" />
        <BeginLeadIn Id="203" />
        <SetPiercingMode Id="204" Value="Fine" />
        <ExecPiercing Id="205" />
        <LineTo Id="206" X="45.576775358" Y="50.994292454" />
        <ArcTo Id="207" X="47.071067812" Y="56.571067812" SweepAngle="120" />
        <EndLeadIn Id="208" />
        <BeginCutOut Id="209" Contour="Interior" />
        <ArcTo Id="210" X="48.660254038" Y="54.5" SweepAngle="345" />
        <LineTo Id="211" X="47.071067812" Y="56.571067812" />
        <BeginLeadOut Id="212" />
        <LineTo Id="213" X="46.674391142" Y="56.875448526" />
        <ArcTo Id="214" X="41.179014767" Y="55.105089287" SweepAngle="120" />
        <LineTo Id="215" X="40.127216425" Y="50.216968969" />
        <EndLeadOut Id="216" />
        <EndCutOut Id="217" />
        <SetToolCorrection Id="218" Value="None" />
        <SetToolCorrection Id="219" Value="Right" />
        <MoveLineTo Id="220" X="207" Y="99.5" />
        <BeginLeadIn Id="221" />
        <SetPiercingMode Id="222" Value="Fine" />
        <ExecPiercing Id="223" />
        <LineTo Id="224" X="200" Y="99.5" />
        <EndLeadIn Id="225" />
        <BeginCutOut Id="226" Contour="Exterior" />
        <LineTo Id="227" X="150" Y="99.5" />
        <ExecMicrojoint Id="228" />
        <LineTo Id="229" X="50" Y="99.5" />
        <ExecMicrojoint Id="230" />
        <LineTo Id="231" X="0" Y="99.5" />
        <LineTo Id="232" X="0" Y="49.5" />
        <ExecMicrojoint Id="233" />
        <LineTo Id="234" X="0" Y="-0.5" />
        <LineTo Id="235" X="50" Y="-0.5" />
        <ExecMicrojoint Id="236" />
        <LineTo Id="237" X="150" Y="-0.5" />
        <ExecMicrojoint Id="238" />
        <LineTo Id="239" X="200" Y="-0.5" />
        <LineTo Id="240" X="200" Y="49.5" />
        <ExecMicrojoint Id="241" />
        <LineTo Id="242" X="200" Y="99.5" />
        <BeginLeadOut Id="243" />
        <LineTo Id="244" X="200" Y="104.5" />
        <EndLeadOut Id="245" />
        <EndCutOut Id="246" />
        <SetToolCorrection Id="247" Value="None" />
      </ControlCommands>
    </SubProgram>
  </SubPrograms>
  <ControlCommands>
    <SetClamps Id="248" Value="Off" />
    <CallSubProgram Id="249" SubProgramName="1" X="50" Y="20" Rotation="0" />
    <CallSubProgram Id="250" SubProgramName="2" X="500" Y="50" Rotation="90" />
    <CallSubProgram Id="251" SubProgramName="3" X="800" Y="400" Rotation="180" />
  </ControlCommands>
</CuttingControlProgram>
