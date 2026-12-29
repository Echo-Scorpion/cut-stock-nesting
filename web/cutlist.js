// A deliberately narrow interchange for linear and rectangular demand. It does
// not infer units, map grades or read workbooks. All rows are committed together.
(function install(root) {
  "use strict";
  function columns(mode){
    if(mode!=="linear" && mode!=="panel")throw Error("Cut lists are for saw jobs only.");
    return ["id","order","part","revision","material","qty","unit",
      ...(mode==="linear"?["section","length"]:["thickness","length","width","angles"])];
  }
  function readRows(text) {
    if(typeof text!=="string"||new TextEncoder().encode(text).length>1048576)throw Error("Use a cut list of at most 1 MiB.");
    text=text.replace(/^\uFEFF/,"").replace(/\r\n?/g,"\n");
    const sep=text.split("\n",1)[0].includes("\t")?"\t":",";
    const rows=[];
    let field="",row=[],quoted=false,closed=false;
    for(let i=0;i<text.length;i++){
      const ch=text[i];
      if(quoted){
        if(ch==='"'){
          if(text[i+1]==='"'){field+='"';i++;}
          else {quoted=false;closed=true;}
        } else if(ch==="\n")throw Error("Use one physical line per demand row.");
        else field+=ch;
      } else if(ch===sep||ch==="\n"){
        row.push(field);field="";closed=false;
        if(ch==="\n"){rows.push(row);row=[];}
      } else if(ch==='"'&&!field&&!closed)quoted=true;
      else if(closed||ch==='"')throw Error("Check quotes in row "+(rows.length+1)+".");
      else field+=ch;
      if(rows.length>129||row.length>11)throw Error("Check the column count and limit the list to 128 demand lines.");
    }
    if(quoted)throw Error("Unclosed quote in the cut list.");
    if(field||row.length||closed)rows.push(row.concat([field]));
    return rows;
  }
  function parseCutList(text,mode,unit) {
    const rows=readRows(text),cols=columns(mode);
    if(rows.length<2||rows.length>129)throw Error("Provide one header and 1–128 demand rows.");
    const header=rows.shift();
    if(header.length!==cols.length||!cols.every(k=>header.includes(k)))throw Error("Expected these column names exactly once. "+cols.join(", "));
    return rows.map((cells,i)=>{
      const fail=msg=>{throw Error("Row "+(i+2)+". "+msg);};
      if(cells.length!==header.length)fail("Check the number of fields.");
      const p={};
      for(let k=0;k<header.length;k++){
        const name=header[k],value=cells[k];
        if(!value||value!==value.trim()||/[\0-\x1f\x7f]/.test(value))fail("Check spaces or a missing value in "+name+".");
        if(name==="unit"){
          if(value!==unit)fail("Expected "+unit+" for this job.");
        }else if(name==="qty"){
          if(!/^[1-9]\d{0,2}$/.test(value)||Number(value)>512)fail("Quantity must be a whole number from 1 to 512.");
          p.qty=Number(value);
        }else if(["length","width","thickness"].includes(name)){
          if(!/^\d+(\.\d{1,3})?$/.test(value)||Number(value)<=0||Number(value)>100000)
            fail(name+" must be positive and use up to three decimal places.");
          p[name]=Number(value);
        }else if(name==="angles"){
          if(!["0","90","0|90","90|0"].includes(value))fail("Use 0, 90 or 0|90 for allowed panel angles.");
          p.angles=value.split("|").map(Number);
        }else p[name]=value;
      }
      return p;
    });
  }
  const cutlist={parseCutList,columns};
  if(typeof module!=="undefined"&&module.exports)module.exports=cutlist;
  else root.cutlist=cutlist;
})(globalThis);
