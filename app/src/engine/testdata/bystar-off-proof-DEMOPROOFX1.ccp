<?xml version="1.0" encoding="utf-8"?>
<CuttingControlProgram MeasurementSystem="Metric" Thickness="3">
  <Technology />
  <ApplicationFlat PlanWidth="800" PlanHeight="500" SheetWidth="1000" SheetHeight="500" />
  <SubPrograms>
    <SubProgram Id="1" Name="1" PartNumber="1" PartWidth="200" PartHeight="100">
      <ControlCommands>
        <SetOperationMode Id="2" Value="3" />
        <SetSensingSensor Id="3" Value="On" />
        <SetToolCorrection Id="4" Value="Right" />
        <MoveLineTo Id="5" X="-7" Y="0" />
        <BeginLeadIn Id="6" />
        <SetPiercingMode Id="7" Value="Fine" />
        <ExecPiercing Id="8" />
        <LineTo Id="9" X="0" Y="0" />
        <EndLeadIn Id="10" />
        <BeginCutOut Id="11" Contour="Exterior" />
        <LineTo Id="12" X="100" Y="0" />
        <ExecMicrojoint Id="13" />
        <LineTo Id="14" X="200" Y="0" />
        <LineTo Id="15" X="200" Y="50" />
        <ExecMicrojoint Id="16" />
        <LineTo Id="17" X="200" Y="100" />
        <LineTo Id="18" X="100" Y="100" />
        <ExecMicrojoint Id="19" />
        <LineTo Id="20" X="0" Y="100" />
        <LineTo Id="21" X="0" Y="50" />
        <ExecMicrojoint Id="22" />
        <LineTo Id="23" X="0" Y="0" />
        <BeginLeadOut Id="24" />
        <LineTo Id="25" X="0" Y="-5" />
        <EndLeadOut Id="26" />
        <EndCutOut Id="27" />
        <SetToolCorrection Id="28" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="29" Name="2" PartNumber="2" PartWidth="150" PartHeight="150">
      <ControlCommands>
        <SetOperationMode Id="30" Value="3" />
        <SetToolCorrection Id="31" Value="Left" />
        <MoveLineTo Id="32" X="69.264352139" Y="73.501263426" />
        <BeginLeadIn Id="33" />
        <SetPiercingMode Id="34" Value="Fine" />
        <ExecPiercing Id="35" />
        <LineTo Id="36" X="62.502602921" Y="71.690532216" />
        <ArcTo Id="37" X="59.138585297" Y="59.143286087" SweepAngle="120" />
        <EndLeadIn Id="38" />
        <BeginCutOut Id="39" Contour="Interior" />
        <LineTo Id="40" X="61.440720681" Y="57.044612386" />
        <ArcTo Id="41" X="58.372299363" Y="59.841848018" SweepAngle="349.411764706" />
        <LineTo Id="42" X="59.138585297" Y="59.143286087" />
        <BeginLeadOut Id="43" />
        <LineTo Id="44" X="59.508089756" Y="58.806438265" />
        <ArcTo Id="45" X="68.300686065" Y="60.468900161" SweepAngle="108.876503631" />
        <LineTo Id="46" X="70.402297047" Y="65.005774777" />
        <EndLeadOut Id="47" />
        <EndCutOut Id="48" />
        <SetToolCorrection Id="49" Value="None" />
        <SetToolCorrection Id="50" Value="Right" />
        <MoveLineTo Id="51" X="17.017243943" Y="17.017243943" />
        <BeginLeadIn Id="52" />
        <SetPiercingMode Id="53" Value="Fine" />
        <ExecPiercing Id="54" />
        <LineTo Id="55" X="21.966991411" Y="21.966991411" />
        <EndLeadIn Id="56" />
        <BeginCutOut Id="57" Contour="Exterior" />
        <ArcTo Id="58" X="17.024215998" Y="27.420503688" SweepAngle="354.375" />
        <LineTo Id="59" X="21.966991411" Y="21.966991411" />
        <BeginLeadOut Id="60" />
        <LineTo Id="61" X="22.337466974" Y="21.631211934" />
        <LineTo Id="62" X="18.82556051" Y="18.072207439" />
        <EndLeadOut Id="63" />
        <EndCutOut Id="64" />
        <SetToolCorrection Id="65" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="66" Name="3" PartNumber="3" PartWidth="240" PartHeight="160">
      <ControlCommands>
        <SetOperationMode Id="67" Value="2" />
        <SetToolCorrection Id="68" Value="Right" />
        <MoveLineTo Id="69" X="98" Y="12.8" />
        <BeginCutOut Id="70" Contour="Unknown" />
        <LineTo Id="71" X="98" Y="24.8" />
        <LineTo Id="72" X="104" Y="24.8" />
        <LineTo Id="73" X="106" Y="22.8" />
        <LineTo Id="74" X="106" Y="14.8" />
        <LineTo Id="75" X="104" Y="12.8" />
        <LineTo Id="76" X="98" Y="12.8" />
        <EndCutOut Id="77" />
        <SetToolCorrection Id="78" Value="None" />
        <SetToolCorrection Id="79" Value="Right" />
        <MoveLineTo Id="80" X="118" Y="12.8" />
        <BeginCutOut Id="81" Contour="Unknown" />
        <LineTo Id="82" X="110" Y="12.8" />
        <LineTo Id="83" X="110" Y="24.8" />
        <LineTo Id="84" X="118" Y="24.8" />
        <EndCutOut Id="85" />
        <SetToolCorrection Id="86" Value="None" />
        <SetToolCorrection Id="87" Value="Right" />
        <MoveLineTo Id="88" X="110" Y="18.8" />
        <BeginCutOut Id="89" Contour="Unknown" />
        <LineTo Id="90" X="116" Y="18.8" />
        <EndCutOut Id="91" />
        <SetToolCorrection Id="92" Value="None" />
        <SetToolCorrection Id="93" Value="Right" />
        <MoveLineTo Id="94" X="122" Y="12.8" />
        <BeginCutOut Id="95" Contour="Unknown" />
        <LineTo Id="96" X="122" Y="24.8" />
        <LineTo Id="97" X="126" Y="18.8" />
        <LineTo Id="98" X="130" Y="24.8" />
        <LineTo Id="99" X="130" Y="12.8" />
        <EndCutOut Id="100" />
        <SetToolCorrection Id="101" Value="None" />
        <SetToolCorrection Id="102" Value="Right" />
        <MoveLineTo Id="103" X="136" Y="12.8" />
        <BeginCutOut Id="104" Contour="Unknown" />
        <LineTo Id="105" X="134" Y="14.8" />
        <LineTo Id="106" X="134" Y="22.8" />
        <LineTo Id="107" X="136" Y="24.8" />
        <LineTo Id="108" X="140" Y="24.8" />
        <LineTo Id="109" X="142" Y="22.8" />
        <LineTo Id="110" X="142" Y="14.8" />
        <LineTo Id="111" X="140" Y="12.8" />
        <LineTo Id="112" X="136" Y="12.8" />
        <EndCutOut Id="113" />
        <SetToolCorrection Id="114" Value="None" />
        <SetOperationMode Id="115" Value="3" />
        <SetToolCorrection Id="116" Value="Left" />
        <MoveLineTo Id="117" X="210" Y="30" />
        <BeginLeadIn Id="118" />
        <SetPiercingMode Id="119" Value="Fine" />
        <ExecPiercing Id="120" />
        <LineTo Id="121" X="208.326967393" Y="29.551712264" />
        <ArcTo Id="122" X="207.878679656" Y="27.878679656" SweepAngle="120" />
        <EndLeadIn Id="123" />
        <BeginCutOut Id="124" Contour="Interior" />
        <ArcTo Id="125" X="207.228361402" Y="28.851949703" SweepAngle="337.5" />
        <LineTo Id="126" X="207.878679656" Y="27.878679656" />
        <BeginLeadOut Id="127" />
        <LineTo Id="128" X="208.294414463" Y="27.60089454" />
        <ArcTo Id="129" X="209.869383369" Y="28.321639255" SweepAngle="120" />
        <LineTo Id="130" X="210.032684589" Y="30.045974696" />
        <EndLeadOut Id="131" />
        <EndCutOut Id="132" />
        <SetToolCorrection Id="133" Value="None" />
        <SetOperationMode Id="134" Value="4" />
        <SetToolCorrection Id="135" Value="Left" />
        <MoveLineTo Id="136" X="210" Y="130" />
        <BeginLeadIn Id="137" />
        <SetPiercingMode Id="138" Value="Fine" />
        <ExecPiercing Id="139" />
        <LineTo Id="140" X="207.211612321" Y="129.252853773" />
        <ArcTo Id="141" X="206.464466094" Y="126.464466094" SweepAngle="120" />
        <EndLeadIn Id="142" />
        <BeginCutOut Id="143" Contour="Interior" />
        <ArcTo Id="144" X="205.380602337" Y="128.086582838" SweepAngle="337.5" />
        <LineTo Id="145" X="206.464466094" Y="126.464466094" />
        <BeginLeadOut Id="146" />
        <LineTo Id="147" X="206.8802009" Y="126.186680978" />
        <ArcTo Id="148" X="209.580376172" Y="127.207654452" SweepAngle="120" />
        <LineTo Id="149" X="210.046274842" Y="130.05656157" />
        <EndLeadOut Id="150" />
        <EndCutOut Id="151" />
        <SetToolCorrection Id="152" Value="None" />
        <SetToolCorrection Id="153" Value="Left" />
        <MoveLineTo Id="154" X="30" Y="130" />
        <BeginLeadIn Id="155" />
        <SetPiercingMode Id="156" Value="Fine" />
        <ExecPiercing Id="157" />
        <LineTo Id="158" X="27.211612321" Y="129.252853773" />
        <ArcTo Id="159" X="26.464466094" Y="126.464466094" SweepAngle="120" />
        <EndLeadIn Id="160" />
        <BeginCutOut Id="161" Contour="Interior" />
        <ArcTo Id="162" X="25.380602337" Y="128.086582838" SweepAngle="337.5" />
        <LineTo Id="163" X="26.464466094" Y="126.464466094" />
        <BeginLeadOut Id="164" />
        <LineTo Id="165" X="26.8802009" Y="126.186680978" />
        <ArcTo Id="166" X="29.580376172" Y="127.207654452" SweepAngle="120" />
        <LineTo Id="167" X="30.046274842" Y="130.05656157" />
        <EndLeadOut Id="168" />
        <EndCutOut Id="169" />
        <SetToolCorrection Id="170" Value="None" />
        <SetOperationMode Id="171" Value="3" />
        <SetToolCorrection Id="172" Value="Left" />
        <MoveLineTo Id="173" X="30" Y="30" />
        <BeginLeadIn Id="174" />
        <SetPiercingMode Id="175" Value="Fine" />
        <ExecPiercing Id="176" />
        <LineTo Id="177" X="28.326967393" Y="29.551712264" />
        <ArcTo Id="178" X="27.878679656" Y="27.878679656" SweepAngle="120" />
        <EndLeadIn Id="179" />
        <BeginCutOut Id="180" Contour="Interior" />
        <ArcTo Id="181" X="27.228361402" Y="28.851949703" SweepAngle="337.5" />
        <LineTo Id="182" X="27.878679656" Y="27.878679656" />
        <BeginLeadOut Id="183" />
        <LineTo Id="184" X="28.294414463" Y="27.60089454" />
        <ArcTo Id="185" X="29.869383369" Y="28.321639255" SweepAngle="120" />
        <LineTo Id="186" X="30.032684589" Y="30.045974696" />
        <EndLeadOut Id="187" />
        <EndCutOut Id="188" />
        <SetToolCorrection Id="189" Value="None" />
        <SetToolCorrection Id="190" Value="Right" />
        <MoveLineTo Id="191" X="-7" Y="0" />
        <BeginLeadIn Id="192" />
        <SetPiercingMode Id="193" Value="Fine" />
        <ExecPiercing Id="194" />
        <LineTo Id="195" X="0" Y="0" />
        <EndLeadIn Id="196" />
        <BeginCutOut Id="197" Contour="Exterior" />
        <LineTo Id="198" X="53.333333333" Y="0" />
        <ExecMicrojoint Id="199" />
        <LineTo Id="200" X="186.666666667" Y="0" />
        <ExecMicrojoint Id="201" />
        <LineTo Id="202" X="240" Y="0" />
        <LineTo Id="203" X="240" Y="80" />
        <ExecMicrojoint Id="204" />
        <LineTo Id="205" X="240" Y="160" />
        <LineTo Id="206" X="186.666666667" Y="160" />
        <ExecMicrojoint Id="207" />
        <LineTo Id="208" X="53.333333333" Y="160" />
        <ExecMicrojoint Id="209" />
        <LineTo Id="210" X="0" Y="160" />
        <LineTo Id="211" X="0" Y="80" />
        <ExecMicrojoint Id="212" />
        <LineTo Id="213" X="0" Y="0" />
        <BeginLeadOut Id="214" />
        <LineTo Id="215" X="0" Y="-5" />
        <EndLeadOut Id="216" />
        <EndCutOut Id="217" />
        <SetToolCorrection Id="218" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="219" Name="ResidualSheetCuts" PartWidth="0" PartHeight="500">
      <ControlCommands>
        <SetOperationMode Id="220" Value="0" />
        <SetToolCorrection Id="221" Value="None" />
        <SetSensingSensor Id="222" Value="Off" />
        <SetToolCorrection Id="223" Value="Right" />
        <MoveLineTo Id="224" X="800" Y="0" />
        <BeginCutOut Id="225" Contour="Exterior" />
        <SetPiercingMode Id="226" Value="Fine" />
        <ExecPiercing Id="227" />
        <LineTo Id="228" X="800" Y="500" />
        <SetSensingSensor Id="229" Value="Off" />
        <SetSensingSensor Id="230" Value="On" />
        <EndCutOut Id="231" />
        <ExecHighPositioning Id="232" />
        <SetToolCorrection Id="233" Value="None" />
      </ControlCommands>
    </SubProgram>
  </SubPrograms>
  <ControlCommands>
    <SetClamps Id="234" Value="Off" />
    <CallSubProgram Id="235" SubProgramName="1" X="30" Y="30" Rotation="0" />
    <CallSubProgram Id="236" SubProgramName="2" X="300" Y="30" Rotation="0" />
    <CallSubProgram Id="237" SubProgramName="3" X="30" Y="200" Rotation="0" />
    <CallSubProgram Id="238" SubProgramName="ResidualSheetCuts" X="0" Y="0" Rotation="0" />
  </ControlCommands>
</CuttingControlProgram>
