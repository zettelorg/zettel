const bullet = (
  level: number,
  kind: "First" | "Middle" | "Last",
  list: string,
  sign: string,
  text: string,
) =>
  `<p class=MsoListParagraphCxSp${kind} style='margin-left:${level * 0.5}in;mso-add-space:auto;text-indent:-.25in;mso-list:${list} level${level} lfo1'><![if !supportLists]><span style='font-family:Symbol;mso-fareast-font-family:Symbol;mso-bidi-font-family:Symbol'><span style='mso-list:Ignore'>${sign}<span style='font:7.0pt "Times New Roman"'>&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp; </span></span></span><![endif]>${text}<o:p></o:p></p>`;

/**
 * A made-up page as Word puts it on the clipboard: a whole document with styles and XML in its head,
 * `<o:p>` at the end of each paragraph, and lists that are paragraphs with their bullet typed out.
 */
export const word = `<html xmlns:o="urn:schemas-microsoft-com:office:office"
xmlns:w="urn:schemas-microsoft-com:office:word"
xmlns:m="http://schemas.microsoft.com/office/2004/12/omml"
xmlns="http://www.w3.org/TR/REC-html40">

<head>
<meta http-equiv=Content-Type content="text/html; charset=utf-8">
<meta name=ProgId content=Word.Document>
<meta name=Generator content="Microsoft Word 15">
<meta name=Originator content="Microsoft Word 15">
<link rel=File-List href="file:///C:/Users/ana/AppData/Local/Temp/msohtmlclip1/01/clip_filelist.xml">
<!--[if gte mso 9]><xml>
 <w:WordDocument>
  <w:View>Normal</w:View>
  <w:Zoom>0</w:Zoom>
 </w:WordDocument>
</xml><![endif]-->
<style>
<!--
 /* Font Definitions */
 @font-face
	{font-family:"Cambria Math";
	panose-1:2 4 5 3 5 4 6 3 2 4;}
p.MsoNormal, li.MsoNormal, div.MsoNormal
	{mso-style-unhide:no;
	margin:0in;
	font-size:11.0pt;
	font-family:"Calibri",sans-serif;}
-->
</style>
</head>

<body lang=EN-US style='tab-interval:.5in;word-wrap:break-word'>
<!--StartFragment-->

<h1>Meeting notes<o:p></o:p></h1>

<p class=MsoNormal>We agreed on <b style='mso-bidi-font-weight:normal'>three</b>
things, <i style='mso-bidi-font-style:normal'>mostly</i>. One is <u>urgent</u>
and one is <s>done</s>. See <a href="https://example.org/minutes"><span
class=MsoHyperlink>the minutes</span></a>.<o:p></o:p></p>

<h2>Points<o:p></o:p></h2>

${bullet(1, "First", "l0", "·", "Ship the import")}

${bullet(2, "Middle", "l0", "o", "With attachments")}

${bullet(1, "Middle", "l1", "1.", "Write the release notes")}

${bullet(1, "Last", "l1", "2.", "Tell <b>everybody</b>")}

<p class=MsoNormal><o:p>&nbsp;</o:p></p>

<table class=MsoTableGrid border=1 cellspacing=0 cellpadding=0
 style='border-collapse:collapse;border:none;mso-border-alt:solid windowtext .5pt;
 mso-yfti-tbllook:1184;mso-padding-alt:0in 5.4pt 0in 5.4pt'>
 <tr style='mso-yfti-irow:0;mso-yfti-firstrow:yes'>
  <td width=312 valign=top style='width:233.75pt;border:solid windowtext 1.0pt;
  padding:0in 5.4pt 0in 5.4pt'>
  <p class=MsoNormal><b>Owner</b><o:p></o:p></p>
  </td>
  <td width=312 valign=top style='width:233.75pt;border:solid windowtext 1.0pt;
  padding:0in 5.4pt 0in 5.4pt'>
  <p class=MsoNormal><b>Due</b><o:p></o:p></p>
  </td>
 </tr>
 <tr style='mso-yfti-irow:1;mso-yfti-lastrow:yes'>
  <td width=312 valign=top style='width:233.75pt;border:solid windowtext 1.0pt;
  padding:0in 5.4pt 0in 5.4pt'>
  <p class=MsoNormal>Mara<o:p></o:p></p>
  </td>
  <td width=312 valign=top style='width:233.75pt;border:solid windowtext 1.0pt;
  padding:0in 5.4pt 0in 5.4pt'>
  <p class=MsoNormal>14 January<o:p></o:p></p>
  </td>
 </tr>
</table>

<p class=MsoNormal><span style='mso-no-proof:yes'><v:shape id="Picture_x0020_1"
 o:spid="_x0000_i1025" type="#_x0000_t75" style='width:120pt;height:80pt'>
 <v:imagedata src="file:///C:/Users/ana/AppData/Local/Temp/msohtmlclip1/01/clip_image001.png"
  o:title="chart"/>
</v:shape><img width=160 height=107
src="file:///C:/Users/ana/AppData/Local/Temp/msohtmlclip1/01/clip_image001.png"
alt="A chart" v:shapes="Picture_x0020_1"></span><o:p></o:p></p>

<p class=MsoNormal>That is all.<o:p></o:p></p>

<!--EndFragment-->
</body>

</html>`;
