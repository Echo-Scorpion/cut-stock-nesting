// Coordinates exported by the solver are in the job unit, origin at bottom left.
// Render SVG at a fixed design width, converting to screen Y here and nowhere else.
function esc(s) {
  return String(s).replace(/[&<>"']/g, ch=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"})[ch]);
}
const palette=[
  ["#77c9c1","#246662"],["#ecbb62","#8a5a16"],["#9dbdeb","#395f98"],
  ["#e79c89","#944a3c"],["#acb59c","#4a694c"],["#beb0de","#694b99"],
  ["#8ed0e1","#286477"],["#dcabcb","#88476d"],["#cdd88f","#667523"]
];
const num=(n,prec=3)=>Number(n).toLocaleString("en-US",{maximumFractionDigits:prec});
const dim=(b,unit)=>num(b.length)+(b.width?" × "+num(b.width):"")+" "+unit;
const colors=(j,line)=>palette[j.parts.findIndex(p=>p.id===line)%palette.length];
function spanOf(p) {
  if (!p.outline?.length) return p;
  const xs=p.outline.map(v=>v[0]),ys=p.outline.map(v=>v[1]);
  const x=Math.min(...xs),y=Math.min(...ys);
  return {x,y,length:Math.max(...xs)-x,width:Math.max(...ys)-y};
}
function contourShape(rings,xy) {
  return rings.map(ring=>"M"+ring.map(([x,y])=>xy(x,y).join(",")).join("L")+"Z").join("");
}
function mini(j,p) {
  const b=spanOf(p),s=Math.min(40/b.length,32/(b.width||0));
  const w=b.length*s,h=b.width?b.width*s:9,left=(44-w)/2,top=(38-h)/2;
  const [fill,stroke]=colors(j,p.id);
  const shape=p.outline?.length?
    '<path fill-rule="evenodd" d="'+contourShape([p.outline,...(p.holes||[])],(x,y)=>[left+(x-b.x)*s,top+h-(y-b.y)*s])+'"/>':
    '<rect x="'+left+'" y="'+top+'" width="'+w+'" height="'+h+'" rx="1"/>';
  return '<svg viewBox="0 0 44 38" fill="'+fill+'" stroke="'+stroke+'" aria-hidden="true">'+shape+'</svg>';
}
// Place short labels where there is room inside the polygon and outside any holes.
function centerFor(p) {
  const b=p.bounds;
  if(!p.outline) return [b.x+b.length/2,b.y+b.width/2,Math.min(b.length,b.width)/2];
  let best=[0,0,0];
  for(let u=1;u<14;u++)for(let v=1;v<14;v++) {
    const x=b.x+b.length*u/14, y=b.y+b.width*v/14;
    let inside=false,dist=Infinity;
    for(const ring of [p.outline,...p.holes])for(let i=0,k=ring.length-1;i<ring.length;k=i++) {
      const [a,c]=ring[k],[d,e]=ring[i],dx=d-a,dy=e-c;
      if((c>y)!==(e>y)&&x<dx*(y-c)/dy+a)inside=!inside;
      const t=Math.min(1,Math.max(0,((x-a)*dx+(y-c)*dy)/(dx*dx+dy*dy||1)));
      dist=Math.min(dist,Math.hypot(x-a-t*dx,y-c-t*dy));
    }
    if(inside&&dist>best[2])best=[x,y,dist];
  }
  return best;
}
function drawing(j,plan,index,showLabels,step,standalone=false,settings={},report={}){
  const bars=j.process==="linear", W=1000, layouts=bars?plan.layouts:[plan.layouts[index]];
  if(!layouts[0])return "";
  const length=Math.max(...layouts.map(l=>l.length));
  const scale=bars?914/length:Math.min(865/length,550/layouts[0].width);
  const height=bars?Math.max(170,layouts.length*128+28):layouts[0].width*scale+96;
  const H=height+(standalone?80:0);
  let svg='<svg xmlns="http://www.w3.org/2000/svg" role="img" aria-label="Material layout for '+esc(j.job_id)+'" viewBox="0 0 1000 '+H+'" class="'+(bars?"bars":"sheetSVG")+'" font-family="Segoe UI, Arial, sans-serif" fill="#203847">';
  const line=(x1,y1,x2,y2,style='stroke="#91a4b0" stroke-width="1.1"')=>'<line x1="'+x1+'" x2="'+x2+'" y1="'+y1+'" y2="'+y2+'" '+style+'/>';
  const rect=(x,y,w,h,style)=>'<rect x="'+x+'" y="'+y+'" width="'+w+'" height="'+h+'" '+style+'/>';
  const txt=(x,y,value,size=14,extra='text-anchor="middle"')=>'<text x="'+x+'" y="'+y+'" font-size="'+size+'" pointer-events="none" '+extra+'>'+esc(value)+'</text>';
  if(standalone){
    svg+=rect(0,0,W,H,'fill="#fff"');
    svg+=txt(32,28,"CUTSTOCK   /   "+j.job_id.slice(0,30)+"   /   "+j.process.toUpperCase()+"   /   "+(bars?"All bars":layouts[0].stock_id.slice(0,30)),16,'font-weight="650"');
    svg+=txt(32,H-16,"Planning only  ·  "+plan.summary.placed+" of "+plan.summary.requested+" placed  ·  "+plan.status+"  ·  Check the full job and plan before review.",14,'text-anchor="start"');
    svg+='<g transform="translate(0 42)">';
  }
  svg+='<defs><pattern id="hatch" width="9" height="9" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="9" height="9" fill="#e4eaec"/><line x1="0" x2="0" y1="0" y2="9" stroke="#a9bbc4" stroke-width="2"/></pattern><pattern id="exclude" width="7" height="7" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="7" height="7" fill="#ffebe6"/><path d="M0 0V7" stroke="#b14629" stroke-width="2"/></pattern></defs>';
  let globalStep=0;
  for(const [i,l] of layouts.entries()){
    const w=l.length*scale,h=bars?58:l.width*scale;
    const left=bars?43:(W-w)/2+12,top=bars?61+i*128:60;
    const X=x=>left+x*scale,Y=y=>top+h-y*scale,edge=(report.approximation?.required_edge??j.policy.edge)*scale;
    const clamp=bars?(settings.clamp_end??0)*scale:0;
    const rule=settings.stock_rules?.find(r=>r.stock_id===l.stock_id);
    if(bars){
      svg+=txt(left,top-15,l.stock_id.slice(0,28)+"   ·   "+dim(l,j.unit)+"   ·   "+l.section.slice(0,32)+"   ·   "+l.material.slice(0,18),16,'font-weight="600"');
      svg+=txt(W-43,top-15,l.utilization_pct+"% used",15,'text-anchor="end"');
    } else {
      const tx=left+w/2,ty=top+h/2;
      svg+=line(left,32,left+w,32)+line(left,24,left,top-7)+line(left+w,24,left+w,top-7);
      svg+=rect(tx-61,17,122,28,'fill="#f6f9fa" rx="3"');
      svg+=txt(tx,37,num(l.length)+" "+j.unit,16,'text-anchor="middle" font-weight="600"');
      const x=left-30;
      svg+=line(x,top,x,top+h)+line(x-8,top,left-7,top)+line(x-8,top+h,left-7,top+h);
      svg+='<g transform="translate('+x+' '+ty+') rotate(-90)">'+rect(-54,-13,108,26,'fill="#f6f9fa"')+txt(0,5,num(l.width)+" "+j.unit,16,'text-anchor="middle" font-weight="600"')+'</g>';
    }
    if(rule?.boundary){
      svg+='<path d="'+contourShape([rule.boundary],(x,y)=>[X(x),Y(y)])+'" fill="#fff" stroke="#526975" stroke-width="1.8"><title>Measured boundary</title></path>';
    }else{
      svg+=rect(left,top,w,h,'fill="url(#hatch)" stroke="#637985" stroke-width="1.35"');
      svg+=rect(left+edge,top+(bars?0:edge),Math.max(0,w-edge*2-clamp),bars?h:Math.max(0,h-edge*2),'fill="#fff" stroke="#95a9b3" stroke-dasharray="5 4"');
    }
    if(clamp)svg+=rect(left+w-edge-clamp,top,clamp,h,'fill="#b34a37" fill-opacity="0.7"');
    for(const zone of rule?.keepouts??[]){
      svg+='<path d="'+contourShape([zone],(x,y)=>[X(x),Y(y)])+'" stroke="#af341c" fill="url(#exclude)" stroke-width="1.4"><title>Keep-out zone</title></path>';
    }
    for (const p of l.placements){
      const b=p.bounds,[fill,stroke]=colors(j,p.line);
      const identity=p.part+"  ·  "+p.line+" / "+p.copy+"  ·  Rev "+p.revision+"  ·  "+p.order+"  ·  "+dim(b,j.unit)+(bars?"":"  ·  "+p.angle+"°");
      const attrs='fill="'+fill+'" stroke="'+stroke+'" stroke-width="1.2" stroke-linejoin="round"';
      svg+='<g'+(standalone?'':' data-line="'+esc(p.line)+'" tabindex="0" role="button" aria-label="'+esc(identity)+'"')+'><title>'+esc(identity)+'</title>';
      if(p.outline)svg+='<path fill-rule="evenodd" d="'+contourShape([p.outline,...p.holes],(x,y)=>[X(x),Y(y)])+'" '+attrs+'/>';
      else svg+=rect(X(b.x),bars?top:Y(b.y+b.width),b.length*scale,bars?h:b.width*scale,attrs);
      if(showLabels){
        const [cx,cy,rad]=bars?[b.x+b.length/2,0,h/2/scale]:centerFor(p);
        const x=X(cx),y=bars?top+h/2:Y(cy);
        const maxW=p.outline?rad*1.72*scale:b.length*scale-6;
        const id=p.line.length>6?"#"+(j.parts.findIndex(a=>a.id===p.line)+1):p.line;
        const label=bars?id+" · "+num(b.length):id;
        if(maxW>label.length*9.5 && rad*scale>9) {
          const labelSize=rad*scale>=15?15:12;
          const dims=num(b.length)+" × "+num(b.width);
          const room=!bars&&!p.outline&&rad*scale>23&&maxW>dims.length*8;
          svg+=txt(x,y+(room?-3:5),label,labelSize,'text-anchor="middle" font-weight="680" fill="#172e39"');
          if(room)svg+=txt(x,y+15,dims,13);
        }
      }
      svg+='</g>';
    }
    for(const cut of l.cuts){
      globalStep++;
      const current=step===globalStep;
      if(step===0||globalStep>step)continue;
      const x=cut.axis==="x"?cut.at:cut.before.x,y=cut.axis==="y"?cut.at:cut.before.y;
      const sx=X(x),sy=bars?top:Y(y+(cut.axis==="y"?0:cut.before.width));
      svg+=line(sx,sy,cut.axis==="x"?sx:X(x+cut.before.length),cut.axis==="x"?(bars?top+h:Y(y)):sy,
        'stroke="'+(current?"#ba2f0e":"#455566")+'" stroke-width="'+(current?4:1.7)+'" '+(current?'':'stroke-dasharray="4 3"'));
      if(current)svg+='<circle cx="'+sx+'" cy="'+sy+'" r="6" fill="#ba2f0e" stroke="white" stroke-width="2"/>';
    }
  }
  return svg+(standalone?"</g>":"")+"</svg>";
}
