const fs=require('fs'),L=require('./lib');const{chromium}=require('playwright');
module.exports=async(rows,out,z=2)=>{const cw=112*z,ch=(74+16+56)*z; // each cell: big half-ring crop zoomed, plus 1x real on three colors
 let g='',y=0;const bg=['#3f6fd0','#8d4d63','#5b3fb0'];const n=Math.max(...rows.map(r=>r[1].length));
 for(const[name,items]of rows){let x=0;for(const[k,ls]of items){
  g+=`<g transform="translate(${x*cw},${y*ch})"><rect width="${cw-4}" height="${ch-4}" fill="${bg[0]}"/><g transform="translate(${cw/2},${(60)*z}) scale(${z*1.55})"><g clip-path="url(#c)"><g transform="translate(0,52)">${L.dial(ls)}</g></g></g>`;
  bg.forEach((b,i)=>g+=`<g transform="translate(${i*cw/3},${88*z})"><rect width="${cw/3-1}" height="${56*z}" fill="${b}"/><g transform="translate(${cw/6},${34*z*.98}) scale(${z*.5})">${L.dial(ls,null,['#5bb8ff','#ff9a5c','#b98cff'][i])}</g></g>`);
  g+=`<text x="6" y="16" fill="#fff" font-size="14">${name}·${k}</text></g>`;x++}y++}
 const w=n*cw,h=y*ch,b=await chromium.launch(),p=await b.newPage({viewport:{width:w,height:h}});
 await p.setContent(`<body style="margin:0"><svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><defs><clipPath id="c"><rect x="-34" y="-28" width="68" height="42"/></clipPath></defs>${g}</svg>`);await p.screenshot({path:out});await b.close()};
