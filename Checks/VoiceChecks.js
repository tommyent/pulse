#!/usr/bin/env node
// Fake native helper for CodexSessionChecks; no audio devices or network.
const assert = require('node:assert/strict');
const stderr = require('node:fs').fstatSync(2);
assert(stderr.isFile() && (stderr.mode & 0o777) === 0o600 && stderr.nlink === 0,
  'voice stderr must be a private, unlinked temporary file');
let buffer = Buffer.alloc(0), stage = 'hello', controls = 0, dying = false, refusing = false;
function send(message) {
  const body = Buffer.from(JSON.stringify(message));
  const head = Buffer.alloc(4); head.writeUInt32BE(body.length);
  const frame = Buffer.concat([head, body]);
  process.stdout.write(frame.subarray(0, 2));
  setTimeout(() => process.stdout.write(frame.subarray(2)), 15);
}
process.stdin.on('data', chunk => {
  buffer = Buffer.concat([buffer, chunk]);
  while (buffer.length >= 4 && buffer.length >= 4 + buffer.readUInt32BE()) {
    const length = buffer.readUInt32BE();
    const m = JSON.parse(buffer.subarray(4, length + 4));
    buffer = buffer.subarray(length + 4);
    if (m.type === 'hello') {
      assert.equal(stage, 'hello'); assert.equal(m.protocol, 1); assert.equal(m.buildCommit, 'fixture');
      assert.equal(process.env.GST_REGISTRY, '/dev/null');
      stage = 'initializeRuntime'; send({type:'ready'});
    } else if (m.type === 'initializeRuntime') {
      assert.equal(stage, m.type);
      const claims = Number(require('../manifest.json').appVersion.split('.')[1]) >= 178;   // older helpers don't know the message
      stage = claims ? 'claimVoice' : 'startTransport'; send({type:'runtimeReady'});
    } else if (m.type === 'claimVoice') {
      assert.equal(stage, m.type); stage = 'startTransport';
      // a path as Rust's OsString writes it: the real helper exits at a plain string
      assert(Buffer.from(m.lockPath.Unix).toString().endsWith('/Library/Application Support/com.openai.codex/voice.lock'));
      if (require('node:fs').existsSync(require('node:path').join(__dirname, '..', 'voice-held'))) return;   // as while another Codex talks
      send({type:'voiceClaimed'});
    } else if (m.type === 'startTransport') {
      assert.equal(stage, m.type); stage = 'applyAnswer'; send({type:'offer', sdp:'fixture-offer'});
    } else if (m.type === 'applyAnswer') {
      assert.equal(stage, m.type);
      if (m.sdp === 'malformed-frame') { process.stdout.write(Buffer.from([0, 3, 0, 0])); return; }
      if (m.sdp === 'die-after-devices') dying = true; else if (m.sdp === 'refuse-devices') refusing = true; else assert.equal(m.sdp, 'fixture-answer');
      stage = 'openDevices'; send({type:'transportReady'});
    } else if (m.type === 'openDevices') {
      const version = require('../manifest.json').appVersion;
      assert.deepEqual(m, version.startsWith('0.160.') ? {type:'openDevices'} : {type:'openDevices', selection:{}},
        'the audio-device request must match the installed helper schema');
      if (refusing) { process.stderr.write('fixture: unknown field in openDevices\n'); process.exit(1); }   // as a helper whose protocol changed
      assert.equal(stage, m.type); stage = 'controls'; send({type:'devicesOpened'});
      if (dying) setTimeout(() => {                        // stands in for an audio device changing under the helper
        process.stderr.write('fixture: input stream error, ending session\n');
        process.exit(1);
      }, 40);
    } else if (m.type === 'setAudioControls') {
      assert.equal(stage, 'controls');
      if (controls++ === 0) assert.equal(m.controls.microphoneMuted, true);
      assert.equal(m.controls.speakerSuppressed, false);
      const hold = require('node:fs').existsSync(require('node:path').join(__dirname, '..', 'hold-controls'));
      if (hold) setTimeout(() => send({type:'audioControlsApplied'}), 2500);
      else send({type:'audioControlsApplied'});
    } else if (m.type === 'inspectAudio') {
      const fs = require('node:fs'), speaker = require('node:path').join(__dirname, '..', 'speaker-peak');
      const peak = fs.existsSync(speaker) ? Number(fs.readFileSync(speaker, 'utf8')) : 1000;
      assert(controls > 0); send({type:'audioState', state:{microphonePeak:0, speakerPeak:peak}});
    } else { throw new Error('unexpected message'); }
  }
});
