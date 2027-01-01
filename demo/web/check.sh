#!/bin/bash
# The checks of out/index.html, a few at once, about a minute; and the stills. Ends with 1 when one is wrong
# AT_ONCE: 4 browsers at most. SPEED: of this computer, see speed.mjs
cd "$(dirname "$0")/.." || exit 1
D='document.getElementById("page").contentDocument'
# the two words of the bar: inside the window, not cut, on none of its buttons, in one row where it lies across
WORDS="say:Murmuration and Demo in full in the bar,is:(()=>{const r=e=>e.getBoundingClientRect()%b=[...document.querySelectorAll('header button%header a')].map(r)%w=['name'%'demo'].map(i=>document.getElementById(i))%h=r(document.querySelector('header'));return w.every(e=>{const q=r(e);return e.textContent.length>3&&q.width>20&&e.scrollWidth<=Math.ceil(q.width)&&q.left>=0&&q.right<=innerWidth&&q.right<=h.right&&b.every(o=>o.right<=q.left||o.left>=q.right||o.bottom<=q.top||o.top>=q.bottom)})&&(h.height>200||h.height<70)})()"
# the way back to the page about all this: the first one in the bar, whole, and nothing is wider than the window
AWAY="say:Back is the first in the bar and leads to the page,is:(()=>{const a=document.querySelector('header').firstElementChild%q=a.getBoundingClientRect();return a.matches('a')&&a.getAttribute('href')==='../'&&a.title==='About Murmuration'&&q.width>30&&q.height>28&&q.left>=0&&q.top>=0&&q.bottom<=innerHeight&&a.scrollWidth<=Math.ceil(q.width)&&document.documentElement.scrollWidth<=innerWidth&&[...document.querySelectorAll('header button')].every(b=>b.getBoundingClientRect().bottom<=innerHeight)})()"
V="$D.querySelector('#player video')"
FILM='goggles.programs.film'
NOTES='goggles.sound.measured'
rm -rf shots
bad=0
pids=()
# as many browsers at once as the computer has room for: the next ones wait
settle() { for pid in "${pids[@]}"; do wait "$pid" || bad=1; done; pids=(); }
run() { [ ${#pids[@]} -lt "${AT_ONCE:-4}" ] || settle; node web/try.mjs "$@" & pids+=($!); }
# a chosen row, blue, in the lower part of the picture
LOW="is:(()=>{const p=$D.querySelector('canvas').getContext('2d').getImageData(953%700%1%380).data;return Array.from({length:380}%(_%y)=>y*4).some(i=>p[i+2]>100&&p[i+2]-p[i]>45)})()"
# Settings and the wheel, the wheel over the recordings, a right click on a drone, Power as only the wearer may, the bar's Back
run mac "wait:1800,$WORDS,$AWAY,shot:computer,click:1556:76,new,wheel:1200:600:11,say:the wheel chooses a row further down,$LOW,shot:wheel,click:181:602,new,shot:power,back-button,wait:300,back,wait:500,click:1312:838,new,wheel:900:600:5,new,back-button,new,right:290:400,new,shot:right,say:no Remote control off,is:$D.getElementById('off').hidden,say:six buttons beside the picture on a computer,is:(()=>{const c=$D.querySelector('canvas').getBoundingClientRect()%b=[...$D.querySelectorAll('#pad button')].map(e=>e.getBoundingClientRect());return b.length===6&&b.every(q=>q.width>15&&q.height>15&&q.left>=c.right-1&&q.right<=$D.documentElement.clientWidth+1)})(),fps"
# a receiver's picture, and its buttons
run mac "wait:1500,click:739:613,new,wait:1200,click:1052:905,wait:1500,say:a receiver has a picture,is:goggles.world.air()==='picture',say:and it is what one sees,is:(()=>{const p=$D.querySelector('canvas').getContext('2d').getImageData(300%500%1%1).data;return p[0]>120&&p[1]>120&&p[2]<60})(),shot:air,down,wait:600,shot:bar,back-button,wait:800,back-button,wait:900,shot:back,say:no Remote control off,is:$D.getElementById('off').hidden"
# white letters in the lower part of the strip, which the large panel begins over: nothing else there is so light
STRIP="(()=>{const p=$D.querySelector('canvas').getContext('2d').getImageData(660%36%760%9).data;let n=0;for(let i=0;i<p.length;i+=4)n+=Number(Math.min(p[i]%p[i+1]%p[i+2])>140);return n})()"
# below each panel over a receiver's picture that is soft, and sharp beside it, in every picture while they open and close. On a phone the slowest: the largest one
for receiver in Analog:739:1052:905 fpvOS:959:849:291 HDZero:1312:1073:291; do
    IFS=: read -r name tile x y <<< "$receiver"
    run mac "wait:1500,click:$tile:613,wait:1200,click:$x:$y,wait:2600,say:$name has a picture,is:goggles.world.air()==='picture',soft:begin,right,wait:700,shot:$name-channels,back,wait:400,up,wait:600,back,wait:400,left,wait:900,shot:$name-settings,say:the strip is whole below the panel,is:$STRIP>20,back,wait:400,down,wait:400,back,wait:500,say:soft below the panels over $name,soft:end:4"
done
for device in phone tall; do run $device "wait:2500,tap:739:613,wait:1200,tap:1052:905,wait:2000,left,wait:700,shot:soft,fps:moving"; done
settle
# the page beside them: its tabs, its Screen with a click
run mac "wait:1500,web:/,say:recordings on the web page,is:$D.querySelectorAll('.clip').length>5,shot:recordings,web:/logs,shot:logs,web:/settings,say:sections on the web page,is:$D.querySelectorAll('#sections a').length>5,shot:web,web:/screen,wait:500,say:Home on the web page's Screen,is:$D.body.classList.contains('live'),click:1556:76,new,shot:screen,back,wait:300"
settle
# each tab that is there opens by a click, and is then the one that is lit
run mac "wait:1500,web:/,js:(async()=>{for(const to of [...$D.querySelectorAll('.tabs nav a')].map(a=>a.getAttribute('href'))){$D.querySelector('.tabs a[href=\"'+to+'\"]').click();await new Promise(r=>setTimeout(r%900));if($D.querySelector('.tabs a[aria-current]')?.getAttribute('href')!==to)return window.tabs=to}window.tabs=true})(),say:every tab opens,is:window.tabs,shot:tab"
run phone "wait:2500,$WORDS,$AWAY,say:a phone across is not turned,is:!$D.body.classList.contains('turned'),shot:across,tap:1312:838,new,drag:900:950:800,new,drag:900:950:800,shot:drag,back-button,new,long:290:400,new,shot:long"
run tall "wait:2500,$WORDS,$AWAY,say:a phone upright is turned,is:$D.body.classList.contains('turned'),shot:turned,tap:1312:838,new,drag:900:950:800,new,drag:900:950:800,shot:drag,back-button,new,long:290:400,new,shot:long,back-button,new,js:$D.getElementById('turn').click(),wait:500,say:upright view with buttons,is:!$D.body.classList.contains('turned')&&!$D.getElementById('pad').hidden,shot:upright,fps"
settle
# the background behind Home without the front camera, which is on as delivered: a sky, not one colour. It stands still, and nothing is drawn while nobody presses
SKY="is:(()=>{const p=$D.querySelector('canvas').getContext('2d').getImageData(960%0%1%1080).data;return new Set(Array.from({length:1080}%(_%y)=>p[y*4+2])).size>12})()"
run mac "wait:1500,click:1463:76,wait:900,say:a sky is behind Home,$SKY,say:it stands,stands:1500,down,wait:300,say:also after a press,stands:800"
# a recording on the goggles: it plays, pauses, jumps, runs to its end, and closes
# how much two pixels side by side differ at most in this part of the picture: x, y, width, height
rough() { echo "(()=>{const p=$D.querySelector('canvas').getContext('2d').getImageData($1%$2%$3%$4).data;let n=0;for(let y=0;y<$4;y++)for(let x=1;x<$3;x++){const i=(y*$3+x)*4;n=Math.max(n%Math.abs(p[i]-p[i-4]))}return n})()"; }
run mac "wait:1200,say:recordings have small pictures,is:[253%606%960].every(x=>{const c=$D.querySelector('canvas').getContext('2d').getImageData(x-100%860%200%60).data;return new Set(c).size>30}),click:253:839,wait:900,say:a recording plays,is:$FILM.goes&&$FILM.at>300,moves:500,shot:film,fps:moving,ok,wait:900,say:it is paused,is:!$FILM.goes,js:window.at=$FILM.at,right,wait:900,say:Right goes on by 10 s,is:$FILM.at===Math.floor(window.at)+10000,ok,hold:right:3500,wait:900,say:it runs to its end,is:$FILM.at===520000,back,wait:500,say:Back closes it,is:$FILM===null"
# and on the web page, with its own player and a real video
run mac "wait:1200,web:/,press:.clip button,wait:1500,say:the web page plays,is:!$V.paused&&$V.currentTime>0.5&&$V.videoWidth>=640&&Math.round($V.duration)===520,shot:player,js:void(window.at=$V.currentTime),right,wait:300,say:Right goes on by 10 s there,is:$V.currentTime>window.at+9&&!$V.error,press:#player .under button,say:its button pauses,is:$V.paused,js:void($V.currentTime=519.2),press:#player .under button,wait:1500,say:the last second is there,is:$V.ended&&!$V.error,press:#player .top button[title^=Close],say:its button closes it,is:!$D.getElementById('player').open"
settle
# sounds: none before the first click, then the notes of the set and the volume that are chosen, and none when they are off
run mac "wait:1200,say:silent before the first click,is:!goggles.sound.on&&$NOTES.asked===0,click:1556:76,say:a click sounds,is:goggles.sound.on&&$NOTES.asked===1&&$NOTES.notes.length>1,down,down,down,down,down,right,down,ok,wait:400,js:void(window.duty=$NOTES.notes[0][1]),down,right,right,right,right,right,wait:500,say:the volume counts,is:$NOTES.notes[0][1]>window.duty&&/volume=100/.test(goggles.world.read('data/tinkerglass/config/home.conf')),js:void(window.hz=$NOTES.notes[0][0]),up,right,wait:500,say:another set sounds otherwise,is:$NOTES.notes[0][0]!==window.hz,shot:sound,right,wait:500,js:void(window.asked=$NOTES.asked),down,wait:300,say:Off is silent,is:/sound=Off/.test(goggles.world.read('data/tinkerglass/config/home.conf'))&&$NOTES.asked===window.asked"
# the eye: the room behind Home, computed. It is there from the beginning, goes away with a click and comes again with one
EYE="is:(()=>{const p=$D.querySelector('canvas').getContext('2d').getImageData(700%60%1%1).data;return p[2]>110})()"
run mac "wait:2300,say:the front camera shows a landscape from the beginning,$EYE,moves:600,say:it is soft behind a button,is:$(rough 1410 760 60 160)<4,shot:camera,fps:moving,later:130000,say:the landscape rests,stands:800,click:1463:76,wait:900,say:the eye takes it away,is:!(${EYE#is:}),motion:less,click:1463:76,wait:1300,say:the landscape stands without motion,$EYE,stands:800"
run tall "wait:2500,tap:253:839,wait:1200,say:a recording plays on a phone,is:$FILM.goes,shot:film,fps:moving,back-button,wait:1700,shot:camera,fps:moving"
run mac "wait:1200,click:1556:76,wait:300,say:Status has the version of the tree,is:goggles.world.read('vendor/tinkerglass/current/index').includes('\nversion $(cat out/version)\n'),shot:status,web:/settings,say:Status says its number and its name,is:'$(cat out/version)'.split(/-(.*)/).slice(0%2).every((part) => $D.body.textContent.includes(part))"
node web/private.mjs out/index.html & pids+=($!)
settle
# one file of 3.5 MB at most, and never a word to the visitor's own camera or microphone
size=$(wc -c < out/index.html)
if [ "$size" -gt 3500000 ]; then echo "WRONG size: $size bytes"; bad=1; fi
if grep -qE "getUserMedia|mediaDevices|enumerateDevices" out/index.html; then echo "WRONG: the page asks for a camera"; bad=1; fi
mkdir -p stills
for still in mac-computer:computer mac-film:recording mac-player:web-recording mac-camera:front-camera mac-status:status tall-film:phone-recording tall-turned:phone-turned tall-upright:phone-upright mac-web:web-page; do cp "shots/${still%:*}.png" "stills/${still#*:}.png" || bad=1; done
[ $bad = 0 ] && echo "checks: all right" || echo "checks: WRONG"
exit $bad
