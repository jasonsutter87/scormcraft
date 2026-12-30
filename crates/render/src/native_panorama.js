// What `web::paint` does in Rust, for the Mac app's window.
const from = document.getElementById($SOURCE), to = document.getElementById($CANVAS);
if (!from || !to) return false;
const video = from.tagName === 'VIDEO';
if (video && ((from.paused && !$ALWAYS) || from.readyState < 2)) return true;
const r = to.getBoundingClientRect();
const k = Math.min(devicePixelRatio, $MOST / Math.max(r.width, r.height, 1));
const w = Math.round(r.width * k), h = Math.round(r.height * k);
if (!w || !h) return true;
let p = window.scormcraftPanorama;
try {
  if (!p || p.gl.isContextLost()) {
    const canvas = document.createElement('canvas');
    const gl = canvas.getContext('webgl');
    if (!gl) return false;
    const program = gl.createProgram();
    for (const [kind, code] of [[gl.VERTEX_SHADER, $VERTEX], [gl.FRAGMENT_SHADER, $FRAGMENT]]) {
      const s = gl.createShader(kind);
      gl.shaderSource(s, code);
      gl.compileShader(s);
      gl.attachShader(program, s);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return false;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const at = gl.getAttribLocation(program, 'p');
    gl.enableVertexAttribArray(at);
    gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 1);
    p = window.scormcraftPanorama = { canvas, gl, view: gl.getUniformLocation(program, 'v'), most: gl.getParameter(gl.MAX_TEXTURE_SIZE), loaded: '' };
  }
  const { canvas, gl } = p;
  const key = video ? '' : $SOURCE + ' ' + from.currentSrc;
  if (!key || p.loaded !== key) {
    p.loaded = '';
    let picture = from;
    const side = video ? 0 : Math.max(from.naturalWidth, from.naturalHeight);
    if (side > p.most) {
      picture = document.createElement('canvas');
      picture.width = from.naturalWidth * p.most / side;
      picture.height = from.naturalHeight * p.most / side;
      picture.getContext('2d').drawImage(from, 0, 0, picture.width, picture.height);
    }
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, picture);
    p.loaded = key;
  }
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  gl.viewport(0, 0, w, h);
  gl.uniform4f(p.view, ...$LOOK, w / h);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  if (to.width !== w || to.height !== h) { to.width = w; to.height = h; }
  to.getContext('2d').drawImage(canvas, 0, 0);
  return true;
} catch (e) {
  return false;
}
