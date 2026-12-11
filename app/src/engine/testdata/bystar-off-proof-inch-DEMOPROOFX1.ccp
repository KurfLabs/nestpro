<?xml version="1.0" encoding="utf-8"?>
<CuttingControlProgram MeasurementSystem="Imperial" Thickness="0.118110236">
  <Technology />
  <ApplicationFlat PlanWidth="31.496062992" PlanHeight="20.68503937" SheetWidth="39.37007874" SheetHeight="19.68503937" />
  <SubPrograms>
    <SubProgram Id="1" Name="1" PartNumber="1" PartWidth="7.874015748" PartHeight="3.937007874">
      <ControlCommands>
        <SetOperationMode Id="2" Value="3" />
        <SetSensingSensor Id="3" Value="On" />
        <SetToolCorrection Id="4" Value="Right" />
        <MoveLineTo Id="5" X="-0.094488189" Y="0.181102362" />
        <BeginLeadIn Id="6" />
        <SetPiercingMode Id="7" Value="Fine" />
        <ExecPiercing Id="8" />
        <LineTo Id="9" X="0.181102362" Y="0.181102362" />
        <EndLeadIn Id="10" />
        <BeginCutOut Id="11" Contour="Exterior" />
        <LineTo Id="12" X="4.118110236" Y="0.181102362" />
        <ExecMicrojoint Id="13" />
        <LineTo Id="14" X="8.05511811" Y="0.181102362" />
        <LineTo Id="15" X="8.05511811" Y="2.149606299" />
        <ExecMicrojoint Id="16" />
        <LineTo Id="17" X="8.05511811" Y="4.118110236" />
        <LineTo Id="18" X="4.118110236" Y="4.118110236" />
        <ExecMicrojoint Id="19" />
        <LineTo Id="20" X="0.181102362" Y="4.118110236" />
        <LineTo Id="21" X="0.181102362" Y="2.149606299" />
        <ExecMicrojoint Id="22" />
        <LineTo Id="23" X="0.181102362" Y="0.181102362" />
        <BeginLeadOut Id="24" />
        <LineTo Id="25" X="0.181102362" Y="-0.015748031" />
        <EndLeadOut Id="26" />
        <EndCutOut Id="27" />
        <SetToolCorrection Id="28" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="29" Name="2" PartNumber="2" PartWidth="5.905511811" PartHeight="5.905511811">
      <ControlCommands>
        <SetOperationMode Id="30" Value="3" />
        <SetToolCorrection Id="31" Value="Left" />
        <MoveLineTo Id="32" X="2.53796662" Y="3.074852891" />
        <BeginLeadIn Id="33" />
        <SetPiercingMode Id="34" Value="Fine" />
        <ExecPiercing Id="35" />
        <LineTo Id="36" X="2.271756021" Y="3.00356426" />
        <ArcTo Id="37" X="2.139314382" Y="2.509578192" SweepAngle="120" />
        <EndLeadIn Id="38" />
        <BeginCutOut Id="39" Contour="Interior" />
        <LineTo Id="40" X="2.229949633" Y="2.426953244" />
        <ArcTo Id="41" X="2.109145644" Y="2.537080631" SweepAngle="349.411764706" />
        <LineTo Id="42" X="2.139314382" Y="2.509578192" />
        <BeginLeadOut Id="43" />
        <LineTo Id="44" X="2.153861801" Y="2.496316467" />
        <ArcTo Id="45" X="2.50002701" Y="2.561767723" SweepAngle="108.876503631" />
        <LineTo Id="46" X="2.5827676" Y="2.740384834" />
        <EndLeadOut Id="47" />
        <EndCutOut Id="48" />
        <SetToolCorrection Id="49" Value="None" />
        <SetToolCorrection Id="50" Value="Right" />
        <MoveLineTo Id="51" X="0.480993856" Y="0.851072596" />
        <BeginLeadIn Id="52" />
        <SetPiercingMode Id="53" Value="Fine" />
        <ExecPiercing Id="54" />
        <LineTo Id="55" X="0.675865804" Y="1.045944544" />
        <EndLeadIn Id="56" />
        <BeginCutOut Id="57" Contour="Exterior" />
        <ArcTo Id="58" X="0.481268346" Y="1.260649751" SweepAngle="354.375" />
        <LineTo Id="59" X="0.675865804" Y="1.045944544" />
        <BeginLeadOut Id="60" />
        <LineTo Id="61" X="0.690451456" Y="1.032724879" />
        <LineTo Id="62" X="0.552187422" Y="0.892606592" />
        <EndLeadOut Id="63" />
        <EndCutOut Id="64" />
        <SetToolCorrection Id="65" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="66" Name="3" PartNumber="3" PartWidth="9.448818898" PartHeight="6.299212598">
      <ControlCommands>
        <SetOperationMode Id="67" Value="2" />
        <SetToolCorrection Id="68" Value="Right" />
        <MoveLineTo Id="69" X="4.039370079" Y="0.377952756" />
        <BeginCutOut Id="70" Contour="Unknown" />
        <LineTo Id="71" X="4.039370079" Y="0.850393701" />
        <LineTo Id="72" X="4.275590551" Y="0.850393701" />
        <LineTo Id="73" X="4.354330709" Y="0.771653543" />
        <LineTo Id="74" X="4.354330709" Y="0.456692913" />
        <LineTo Id="75" X="4.275590551" Y="0.377952756" />
        <LineTo Id="76" X="4.039370079" Y="0.377952756" />
        <EndCutOut Id="77" />
        <SetToolCorrection Id="78" Value="None" />
        <SetToolCorrection Id="79" Value="Right" />
        <MoveLineTo Id="80" X="4.826771654" Y="0.377952756" />
        <BeginCutOut Id="81" Contour="Unknown" />
        <LineTo Id="82" X="4.511811024" Y="0.377952756" />
        <LineTo Id="83" X="4.511811024" Y="0.850393701" />
        <LineTo Id="84" X="4.826771654" Y="0.850393701" />
        <EndCutOut Id="85" />
        <SetToolCorrection Id="86" Value="None" />
        <SetToolCorrection Id="87" Value="Right" />
        <MoveLineTo Id="88" X="4.511811024" Y="0.614173228" />
        <BeginCutOut Id="89" Contour="Unknown" />
        <LineTo Id="90" X="4.748031496" Y="0.614173228" />
        <EndCutOut Id="91" />
        <SetToolCorrection Id="92" Value="None" />
        <SetToolCorrection Id="93" Value="Right" />
        <MoveLineTo Id="94" X="4.984251969" Y="0.377952756" />
        <BeginCutOut Id="95" Contour="Unknown" />
        <LineTo Id="96" X="4.984251969" Y="0.850393701" />
        <LineTo Id="97" X="5.141732283" Y="0.614173228" />
        <LineTo Id="98" X="5.299212598" Y="0.850393701" />
        <LineTo Id="99" X="5.299212598" Y="0.377952756" />
        <EndCutOut Id="100" />
        <SetToolCorrection Id="101" Value="None" />
        <SetToolCorrection Id="102" Value="Right" />
        <MoveLineTo Id="103" X="5.535433071" Y="0.377952756" />
        <BeginCutOut Id="104" Contour="Unknown" />
        <LineTo Id="105" X="5.456692913" Y="0.456692913" />
        <LineTo Id="106" X="5.456692913" Y="0.771653543" />
        <LineTo Id="107" X="5.535433071" Y="0.850393701" />
        <LineTo Id="108" X="5.692913386" Y="0.850393701" />
        <LineTo Id="109" X="5.771653543" Y="0.771653543" />
        <LineTo Id="110" X="5.771653543" Y="0.456692913" />
        <LineTo Id="111" X="5.692913386" Y="0.377952756" />
        <LineTo Id="112" X="5.535433071" Y="0.377952756" />
        <EndCutOut Id="113" />
        <SetToolCorrection Id="114" Value="None" />
        <SetOperationMode Id="115" Value="3" />
        <SetToolCorrection Id="116" Value="Left" />
        <MoveLineTo Id="117" X="8.448818898" Y="1.05511811" />
        <BeginLeadIn Id="118" />
        <SetPiercingMode Id="119" Value="Fine" />
        <ExecPiercing Id="120" />
        <LineTo Id="121" X="8.382951472" Y="1.037468987" />
        <ArcTo Id="122" X="8.365302349" Y="0.971601561" SweepAngle="120" />
        <EndLeadIn Id="123" />
        <BeginCutOut Id="124" Contour="Interior" />
        <ArcTo Id="125" X="8.339699268" Y="1.00991928" SweepAngle="337.5" />
        <LineTo Id="126" X="8.365302349" Y="0.971601561" />
        <BeginLeadOut Id="127" />
        <LineTo Id="128" X="8.381669861" Y="0.960665139" />
        <ArcTo Id="129" X="8.443676511" Y="0.989040916" SweepAngle="120" />
        <LineTo Id="130" X="8.450105692" Y="1.056928138" />
        <EndLeadOut Id="131" />
        <EndCutOut Id="132" />
        <SetToolCorrection Id="133" Value="None" />
        <SetOperationMode Id="134" Value="4" />
        <SetToolCorrection Id="135" Value="Left" />
        <MoveLineTo Id="136" X="8.448818898" Y="4.992125984" />
        <BeginLeadIn Id="137" />
        <SetPiercingMode Id="138" Value="Fine" />
        <ExecPiercing Id="139" />
        <LineTo Id="140" X="8.339039855" Y="4.962710778" />
        <ArcTo Id="141" X="8.309624649" Y="4.852931736" SweepAngle="120" />
        <EndLeadIn Id="142" />
        <BeginCutOut Id="143" Contour="Interior" />
        <ArcTo Id="144" X="8.266952848" Y="4.9167946" SweepAngle="337.5" />
        <LineTo Id="145" X="8.309624649" Y="4.852931736" />
        <BeginLeadOut Id="146" />
        <LineTo Id="147" X="8.325992161" Y="4.841995314" />
        <ArcTo Id="148" X="8.432298274" Y="4.88219112" SweepAngle="120" />
        <LineTo Id="149" X="8.450640742" Y="4.994352818" />
        <EndLeadOut Id="150" />
        <EndCutOut Id="151" />
        <SetToolCorrection Id="152" Value="None" />
        <SetToolCorrection Id="153" Value="Left" />
        <MoveLineTo Id="154" X="1.362204724" Y="4.992125984" />
        <BeginLeadIn Id="155" />
        <SetPiercingMode Id="156" Value="Fine" />
        <ExecPiercing Id="157" />
        <LineTo Id="158" X="1.252425682" Y="4.962710778" />
        <ArcTo Id="159" X="1.223010476" Y="4.852931736" SweepAngle="120" />
        <EndLeadIn Id="160" />
        <BeginCutOut Id="161" Contour="Interior" />
        <ArcTo Id="162" X="1.180338675" Y="4.9167946" SweepAngle="337.5" />
        <LineTo Id="163" X="1.223010476" Y="4.852931736" />
        <BeginLeadOut Id="164" />
        <LineTo Id="165" X="1.239377988" Y="4.841995314" />
        <ArcTo Id="166" X="1.345684101" Y="4.88219112" SweepAngle="120" />
        <LineTo Id="167" X="1.364026569" Y="4.994352818" />
        <EndLeadOut Id="168" />
        <EndCutOut Id="169" />
        <SetToolCorrection Id="170" Value="None" />
        <SetOperationMode Id="171" Value="3" />
        <SetToolCorrection Id="172" Value="Left" />
        <MoveLineTo Id="173" X="1.362204724" Y="1.05511811" />
        <BeginLeadIn Id="174" />
        <SetPiercingMode Id="175" Value="Fine" />
        <ExecPiercing Id="176" />
        <LineTo Id="177" X="1.296337299" Y="1.037468987" />
        <ArcTo Id="178" X="1.278688175" Y="0.971601561" SweepAngle="120" />
        <EndLeadIn Id="179" />
        <BeginCutOut Id="180" Contour="Interior" />
        <ArcTo Id="181" X="1.253085095" Y="1.00991928" SweepAngle="337.5" />
        <LineTo Id="182" X="1.278688175" Y="0.971601561" />
        <BeginLeadOut Id="183" />
        <LineTo Id="184" X="1.295055688" Y="0.960665139" />
        <ArcTo Id="185" X="1.357062337" Y="0.989040916" SweepAngle="120" />
        <LineTo Id="186" X="1.363491519" Y="1.056928138" />
        <EndLeadOut Id="187" />
        <EndCutOut Id="188" />
        <SetToolCorrection Id="189" Value="None" />
        <SetToolCorrection Id="190" Value="Right" />
        <MoveLineTo Id="191" X="-0.094488189" Y="-0.125984252" />
        <BeginLeadIn Id="192" />
        <SetPiercingMode Id="193" Value="Fine" />
        <ExecPiercing Id="194" />
        <LineTo Id="195" X="0.181102362" Y="-0.125984252" />
        <EndLeadIn Id="196" />
        <BeginCutOut Id="197" Contour="Exterior" />
        <LineTo Id="198" X="2.280839895" Y="-0.125984252" />
        <ExecMicrojoint Id="199" />
        <LineTo Id="200" X="7.530183727" Y="-0.125984252" />
        <ExecMicrojoint Id="201" />
        <LineTo Id="202" X="9.62992126" Y="-0.125984252" />
        <LineTo Id="203" X="9.62992126" Y="3.023622047" />
        <ExecMicrojoint Id="204" />
        <LineTo Id="205" X="9.62992126" Y="6.173228346" />
        <LineTo Id="206" X="7.530183727" Y="6.173228346" />
        <ExecMicrojoint Id="207" />
        <LineTo Id="208" X="2.280839895" Y="6.173228346" />
        <ExecMicrojoint Id="209" />
        <LineTo Id="210" X="0.181102362" Y="6.173228346" />
        <LineTo Id="211" X="0.181102362" Y="3.023622047" />
        <ExecMicrojoint Id="212" />
        <LineTo Id="213" X="0.181102362" Y="-0.125984252" />
        <BeginLeadOut Id="214" />
        <LineTo Id="215" X="0.181102362" Y="-0.322834646" />
        <EndLeadOut Id="216" />
        <EndCutOut Id="217" />
        <SetToolCorrection Id="218" Value="None" />
      </ControlCommands>
    </SubProgram>
    <SubProgram Id="219" Name="ResidualSheetCuts" PartWidth="0" PartHeight="21.68503937">
      <ControlCommands>
        <SetOperationMode Id="220" Value="0" />
        <SetToolCorrection Id="221" Value="None" />
        <SetToolCorrection Id="222" Value="Right" />
        <MoveLineTo Id="223" X="31.496062992" Y="3" />
        <BeginCutOut Id="224" Contour="Exterior" />
        <SetPiercingMode Id="225" Value="Fine" />
        <ExecPiercing Id="226" />
        <LineTo Id="227" X="31.496062992" Y="2" />
        <SetSensingSensor Id="228" Value="Off" />
        <LineTo Id="229" X="31.496062992" Y="0" />
        <SetSensingSensor Id="230" Value="On" />
        <EndCutOut Id="231" />
        <ExecHighPositioning Id="232" />
        <MoveLineTo Id="233" X="31.496062992" Y="3" />
        <BeginCutOut Id="234" Contour="Exterior" />
        <SetPiercingMode Id="235" Value="NoTime" />
        <ExecPiercing Id="236" />
        <LineTo Id="237" X="31.496062992" Y="4" />
        <LineTo Id="238" X="31.496062992" Y="19.68503937" />
        <SetSensingSensor Id="239" Value="Off" />
        <LineTo Id="240" X="31.496062992" Y="21.68503937" />
        <SetSensingSensor Id="241" Value="On" />
        <EndCutOut Id="242" />
        <ExecHighPositioning Id="243" />
        <SetToolCorrection Id="244" Value="None" />
      </ControlCommands>
    </SubProgram>
  </SubPrograms>
  <ControlCommands>
    <SetClamps Id="245" Value="Off" />
    <CallSubProgram Id="246" SubProgramName="1" X="1" Y="1" Rotation="0" />
    <CallSubProgram Id="247" SubProgramName="2" X="12" Y="1" Rotation="0" />
    <CallSubProgram Id="248" SubProgramName="3" X="1" Y="8" Rotation="0" />
    <CallSubProgram Id="249" SubProgramName="ResidualSheetCuts" X="0" Y="-1" Rotation="0" />
  </ControlCommands>
</CuttingControlProgram>
