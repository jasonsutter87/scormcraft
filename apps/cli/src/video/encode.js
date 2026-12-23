// Runs beside the course's page, in a world of its own that the page's
// stand-in clock doesn't reach, and turns pictures and sound into H.264 and
// AAC with the browser's own encoders.
(() => {
  const RATE = 48000;
  const b64 = (chunk) => {
    const bytes = new Uint8Array(chunk.byteLength);
    chunk.copyTo(bytes);
    return text(bytes);
  };
  const text = (bytes) => {
    let s = '';
    for (let i = 0; i < bytes.length; i += 32768) s += String.fromCharCode(...bytes.subarray(i, i + 32768));
    return btoa(s);
  };
  const about = (c) => c && c.description ? text(new Uint8Array(ArrayBuffer.isView(c.description) ? c.description.buffer.slice(c.description.byteOffset, c.description.byteOffset + c.description.byteLength) : c.description)) : null;
  const drain = (list) => list.splice(0, list.length);
  let failed = null;
  const fail = (e) => { failed = failed || String((e && e.message) || e); };
  const check = () => { if (failed) throw new Error(failed); };

  let canvas, paint, video, step;
  const pictures = [];
  let format = null;
  const picture = (n, key) => {
    const f = new VideoFrame(canvas, { timestamp: Math.round(n * step), duration: Math.round(step) });
    video.encode(f, { keyFrame: key });
    f.close();
  };

  let sound, decoded = new Map(), samples = [], voice = null;

  globalThis.scormcraftEncode = {
    async start(width, height, fps, bitrate) {
      step = 1e6 / fps;
      canvas = new OffscreenCanvas(width, height);
      paint = canvas.getContext('2d', { alpha: false });
      let config = null;
      for (const codec of ['avc1.640028', 'avc1.4d0028', 'avc1.42e028']) {
        const c = { codec, width, height, framerate: fps, bitrate, bitrateMode: 'variable', latencyMode: 'quality', avc: { format: 'avc' } };
        if (typeof VideoEncoder !== 'undefined' && (await VideoEncoder.isConfigSupported(c).catch(() => ({}))).supported) { config = c; break; }
      }
      if (!config) return false;
      video = new VideoEncoder({
        error: fail,
        output(chunk, meta) {
          if (meta && meta.decoderConfig && !format) format = { config: about(meta.decoderConfig), color: meta.decoderConfig.colorSpace || null };
          pictures.push({ n: Math.round(chunk.timestamp / step), key: chunk.type === 'key', data: b64(chunk) });
        },
      });
      video.configure(config);
      return true;
    },
    // Encode frame `n`: a new picture, or the last one again.
    async frame(n, jpeg, key) {
      check();
      if (jpeg) {
        const bytes = Uint8Array.from(atob(jpeg), (c) => c.charCodeAt(0));
        const image = await createImageBitmap(new Blob([bytes], { type: 'image/jpeg' }));
        paint.imageSmoothingQuality = 'high';
        paint.drawImage(image, 0, 0, canvas.width, canvas.height);
        image.close();
      }
      picture(n, key);
      while (video.encodeQueueSize > 4) await new Promise((r) => setTimeout(r, 2));
      check();
      return drain(pictures);
    },
    size() { return [canvas.width, canvas.height]; },
    async finish() {
      await video.flush();
      check();
      video.close();
      return { samples: drain(pictures), format };
    },

    // The sound from `from` to `to` seconds, of `lines` (see clock.js).
    async sound(lines, from, to, last) {
      check();
      if (!sound) {
        let config = null;
        for (const c of [{ codec: 'mp4a.40.2', aac: { format: 'aac' } }, { codec: 'opus' }]) {
          const full = { ...c, sampleRate: RATE, numberOfChannels: 2, bitrate: 128000 };
          if (typeof AudioEncoder !== 'undefined' && (await AudioEncoder.isConfigSupported(full).catch(() => ({}))).supported) { config = full; break; }
        }
        if (!config) throw new Error('this browser can\'t encode sound');
        sound = new AudioEncoder({
          error: fail,
          output(chunk, meta) {
            if (meta && meta.decoderConfig && !voice) voice = { codec: config.codec, config: about(meta.decoderConfig) };
            samples.push({ us: chunk.duration || 0, data: b64(chunk) });
          },
        });
        sound.configure(config);
      }
      const missing = [];
      const context = new OfflineAudioContext(2, Math.round((to - from) * RATE), RATE);
      const wanted = lines.filter((l) => l.volume > 0 && l.until / 1000 > from && l.from / 1000 < to);
      for (const src of [...decoded.keys()]) if (!wanted.some((l) => l.src === src)) decoded.delete(src);
      for (const l of wanted) {
        if (!decoded.has(l.src)) {
          let buffer = null;
          try {
            const r = await fetch(l.src);
            if (!r.ok) throw new Error('missing');
            buffer = await context.decodeAudioData(await r.arrayBuffer());
          } catch {
            // A video may have no sound at all.
            if (!l.video) missing.push(l.src);
          }
          decoded.set(l.src, buffer);
        }
        const buffer = decoded.get(l.src);
        if (!buffer) continue;
        const begins = Math.max(l.from / 1000, from);
        const offset = l.at + (begins - l.from / 1000);
        const lasts = Math.min(l.until / 1000, to) - begins;
        if (offset >= buffer.duration || lasts <= 0) continue;
        const node = new AudioBufferSourceNode(context, { buffer });
        const gain = new GainNode(context, { gain: l.volume });
        node.connect(gain).connect(context.destination);
        node.start(begins - from, offset, lasts);
      }
      const mixed = await context.startRendering();
      const planes = new Float32Array(mixed.length * 2);
      planes.set(mixed.getChannelData(0), 0);
      planes.set(mixed.getChannelData(1), mixed.length);
      const data = new AudioData({ format: 'f32-planar', sampleRate: RATE, numberOfFrames: mixed.length, numberOfChannels: 2, timestamp: Math.round(from * 1e6), data: planes });
      sound.encode(data);
      data.close();
      if (last) { await sound.flush(); sound.close(); }
      while (sound.state === 'configured' && sound.encodeQueueSize > 8) await new Promise((r) => setTimeout(r, 2));
      check();
      return { samples: drain(samples), format: voice, missing };
    },
  };
})();
