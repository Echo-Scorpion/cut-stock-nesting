/* Narrow planning import. Decline unsupported geometry rather than flattening it silently. */
(function install(root) {
  "use strict";
  function parseProfileDXF(source, jobUnit, allowBulges=false) {
    if (source.length > 1048576 || source.includes("\0")) throw Error("Expected an ASCII DXF under 1 MiB.");
    const lines = source.replace(/^\uFEFF/, "").split(/\r\n?|\n/);
    while (lines.length && !lines[lines.length-1].trim()) lines.pop();
    if (lines.length % 2) throw Error("Incomplete DXF group pair.");
    const pairs = [];
    for (let i=0; i<lines.length; i+=2) {
      if (!/^\d+$/.test(lines[i].trim())) throw Error("Invalid DXF group code near line "+(i+1)+".");
      pairs.push([Number(lines[i]), lines[i+1].trim()]);
    }
    function num(s) {
      if (!/^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/.test(s) || !Number.isFinite(Number(s)))
        throw Error("Invalid numeric value in the DXF.");
      return Number(s);
    }
    let group="", units=null, foundEnd=false, seen=false;
    const paths=[];
    function contour(fields) {
      const pts=[],bulges=[];
      let count=null,flag=null,open=null;
      for (const [code,s] of fields) {
        if(code===90){if(count!==null)throw Error("Repeated vertex count.");count=num(s);}
        if(code===70){if(flag!==null)throw Error("Repeated closure flag.");flag=num(s);}
        if([30,38,39,40,41,43,67,210,220].includes(code) && num(s)!==0)
          throw Error("Use flat model-space profiles without line widths.");
        if(code===42){
          if(open!==null||!pts.length||bulges[pts.length-1]!==undefined)
            throw Error("Supply one bulge after each complete vertex.");
          const b=num(s);
          if(b!==0 && allowBulges!==true)throw Error("Arc bulges require a curve tolerance.");
          bulges[pts.length-1]=b;
        }
        if(code===230 && num(s)!==1) throw Error("Only the standard XY plane is supported.");
        if(code===10) {
          if(open!==null)throw Error("Missing polyline Y coordinate.");
          open=num(s);
        }
        if(code===20){
          if(open===null)throw Error("Missing polyline X coordinate.");
          pts.push([open,num(s)]);open=null;
        }
      }
      if(open!==null || count!==pts.length || pts.length<(bulges.some(Boolean)?2:3) || ![1,129].includes(flag))
        throw Error("Each LWPOLYLINE must be closed with a valid vertex count.");
      if (pts.some(pt=>pt.some(x=>Math.abs(x)>100000||Math.abs(Math.round(x*1000)-x*1000)>0.000001)))
        throw Error("DXF coordinates must fit ±100000 and use at most three decimal places.");
      if(pts[0][0]===pts.at(-1)[0]&&pts[0][1]===pts.at(-1)[1]){
        if(bulges[pts.length-1])throw Error("A repeated closing point cannot start an arc.");
        pts.pop();
      }
      if(pts.length>64||pts.length<(bulges.some(Boolean)?2:3))throw Error("Invalid contour vertex count.");
      paths.push({pts,bulges:pts.map((_,i)=>bulges[i]??0)});
    }
    for (let i=0;i<pairs.length;i++){
      const [code,val]=pairs[i];
      if(code===0 && val==="SECTION"){
        if(group || pairs[i+1]?.[0]!==2)throw Error("Invalid DXF section.");
        group=pairs[++i][1];
        if(group==="ENTITIES"){
          if(seen)throw Error("Multiple entity sections.");
          seen=true;
        }
      } else if(code===0 && val==="ENDSEC")group="";
      else if(code===0 && val==="EOF"){
        if(group || i!==pairs.length-1)throw Error("Invalid DXF end marker.");
        foundEnd=true;
      } else if(group==="HEADER" && code===9 && val==="$INSUNITS"){
        if(units!==null||pairs[i+1]?.[0]!==70)throw Error("Expected one explicit DXF unit code.");
        units=({1:"in",4:"mm"})[pairs[++i][1]]||"unknown";
      } else if(group==="ENTITIES" && code===0){
        if(val!=="LWPOLYLINE")throw Error("Unsupported entity "+val+". Supply only closed LWPOLYLINE contours.");
        let end=i+1;while(end<pairs.length && pairs[end][0]!==0)end++;
        contour(pairs.slice(i+1,end));i=end-1;
      }
    }
    if(!foundEnd||!paths.length)throw Error("Expected a complete DXF with a single part.");
    if(units!==jobUnit)throw Error("DXF units must match this job ("+jobUnit+"). Set $INSUNITS explicitly.");
    if(paths.length>9)throw Error("Expected one outline with at most eight openings.");
    // Only identify the proposed outer ring. Rust performs all conversion,
    // containment, topology, bounds and tolerance checks before planning.
    const area=({pts,bulges})=>Math.abs(pts.reduce((a,[x,y],i)=>{
      const [u,v]=pts[(i+1)%pts.length], b=bulges[i], chord2=(u-x)**2+(v-y)**2;
      const angle=4*Math.atan(b);
      const segment=Math.abs(b)<1e-5?2*b*chord2/3:chord2*((1/b+b)/4)**2*(angle-Math.sin(angle));
      if(!Number.isFinite(segment))throw Error("Arc is outside the planning range.");
      return a+x*v-y*u+segment;
    },0));
    paths.sort((a,b)=>area(b)-area(a));
    const result={outline:paths[0].pts,holes:paths.slice(1).map(p=>p.pts)};
    if(paths.some(p=>p.bulges.some(Boolean)))
      result.bulges={outline:paths[0].bulges,holes:paths.slice(1).map(p=>p.bulges)};
    return result;
  }
  if(typeof module!=="undefined"&&module.exports) module.exports={parseProfileDXF};
  else root.parseProfileDXF=parseProfileDXF;
})(globalThis);
