(function(root){
'use strict';
var E=new Array(512),L=new Array(256),x=1,i;
for(i=0;i<255;i+=1){E[i]=x;L[x]=i;x<<=1;if(x&256)x^=285;}
for(i=255;i<512;i+=1)E[i]=E[i-255];
function mul(a,b){return a&&b?E[L[a]+L[b]]:0;}
function rsGen(d){var p=[1],k,j,n,r;for(k=0;k<d;k+=1){n=new Array(p.length+1);for(j=0;j<n.length;j+=1)n[j]=0;r=E[k];for(j=0;j<p.length;j+=1){n[j]^=p[j];n[j+1]^=mul(p[j],r);}p=n;}return p;}
function rsRem(d,el){var g=rsGen(el),r=new Array(el),k,j,f;for(k=0;k<el;k+=1)r[k]=0;for(k=0;k<d.length;k+=1){f=d[k]^r[0];r.shift();r.push(0);for(j=0;j<el;j+=1)r[j]^=mul(g[j+1],f);}return r;}
function vBits(v){var d=v<<12,r=d,k;for(k=17;k>=12;k-=1)if((r>>k)&1)r^=0x1f25<<(k-12);return d|r;}
function enc(txt){
var s=String(txt||''),rb=[],k,j,v11,ver,sz,tot,nb,bcw,ec=20,lb,bits=[],data=[],pt=0,db=[],eb=[],cw=[],g=[],res=[],r,c,ac,ai,aj,ar,cc,vb,fb=0x77c4,bi=0,tb,up=true;
for(k=0;k<s.length&&rb.length<319;k+=1)rb.push(s.charCodeAt(k)&255);
v11=rb.length>76;ver=v11?11:4;sz=v11?61:33;tot=v11?324:80;nb=v11?4:1;bcw=v11?81:80;lb=v11?16:8;
function pb(v,n){for(var b=n-1;b>=0;b-=1)bits.push((v>>b)&1);}
pb(4,4);pb(rb.length,lb);for(k=0;k<rb.length;k+=1)pb(rb[k],8);pb(0,4);
while(bits.length%8!==0)bits.push(0);
for(k=0;k<bits.length;k+=8){var v=0;for(j=0;j<8;j+=1)v=(v<<1)|bits[k+j];data.push(v);}
while(data.length<tot){data.push(pt?17:236);pt=1-pt;}
for(k=0;k<nb;k+=1){var sl=data.slice(k*bcw,(k+1)*bcw);db.push(sl);eb.push(rsRem(sl,ec));}
for(k=0;k<bcw;k+=1)for(j=0;j<nb;j+=1)cw.push(db[j][k]);
for(k=0;k<ec;k+=1)for(j=0;j<nb;j+=1)cw.push(eb[j][k]);
for(r=0;r<sz;r+=1){g[r]=new Array(sz);res[r]=new Array(sz);for(c=0;c<sz;c+=1){g[r][c]=0;res[r][c]=false;}}
function sm(rw,cl,dk){if(rw<0||cl<0||rw>=sz||cl>=sz)return;g[rw][cl]=dk?1:0;res[rw][cl]=true;}
function df(t,l){for(var dr=-1;dr<=7;dr+=1)for(var dc=-1;dc<=7;dc+=1)sm(t+dr,l+dc,dr>=0&&dr<=6&&dc>=0&&dc<=6&&(dr===0||dr===6||dc===0||dc===6||(dr>=2&&dr<=4&&dc>=2&&dc<=4)));}
function da(cr,cl){for(var dr=-2;dr<=2;dr+=1)for(var dc=-2;dc<=2;dc+=1)sm(cr+dr,cl+dc,Math.max(Math.abs(dr),Math.abs(dc))!==1);}
df(0,0);df(0,sz-7);df(sz-7,0);
ac=v11?[6,30,54]:[6,26];
for(ai=0;ai<ac.length;ai+=1)for(aj=0;aj<ac.length;aj+=1){ar=ac[ai];cc=ac[aj];if((ar<9&&cc<9)||(ar<9&&cc>sz-10)||(ar>sz-10&&cc<9))continue;da(ar,cc);}
for(k=8;k<sz-8;k+=1){if(!res[6][k])sm(6,k,k%2===0);if(!res[k][6])sm(k,6,k%2===0);}
sm(sz-8,8,true);
if(ver>=7){vb=vBits(ver);for(k=0;k<18;k+=1){var vd=((vb>>k)&1)===1,vr=Math.floor(k/3),vc=sz-11+(k%3);sm(vr,vc,vd);sm(vc,vr,vd);}}
for(k=0;k<6;k+=1)sm(8,k,((fb>>(14-k))&1)===1);
sm(8,7,((fb>>8)&1)===1);sm(8,8,((fb>>7)&1)===1);sm(7,8,((fb>>6)&1)===1);
for(k=0;k<6;k+=1)sm(5-k,8,((fb>>(5-k))&1)===1);
for(k=0;k<8;k+=1)sm(8,sz-1-k,((fb>>k)&1)===1);
for(k=0;k<7;k+=1)sm(sz-7+k,8,((fb>>(14-k))&1)===1);
tb=cw.length*8;
for(c=sz-1;c>0;c-=2){
if(c===6)c-=1;
for(k=0;k<sz;k+=1){
var rw=up?sz-1-k:k;
for(j=0;j<2;j+=1){
var cl=c-j;
if(!res[rw][cl]){var bt=0;if(bi<tb){bt=(cw[bi>>3]>>(7-(bi&7)))&1;bi+=1;}g[rw][cl]=(rw+cl)%2===0?(bt^1):bt;}
}
}
up=!up;
}
return{size:sz,grid:g};
}
function renderQrSvg(txt,px){
var q=enc(txt),sz=q.size,v=sz+4,w=px||148,d='',r,c;
for(r=0;r<sz;r+=1)for(c=0;c<sz;c+=1)if(q.grid[r][c])d+='M'+(c+2)+','+(r+2)+'h1v1h-1z';
return '<svg class="flx-qr-svg" width="'+w+'" height="'+w+'" viewBox="0 0 '+v+' '+v+'" role="img" aria-label="QR" shape-rendering="crispEdges"><rect width="'+v+'" height="'+v+'" fill="#FFFFFF" /><path d="'+d+'" fill="#111316" /></svg>';
}
root.FlxRouterQr={renderQrSvg:renderQrSvg};
})(window);
