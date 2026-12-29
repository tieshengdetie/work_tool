import qwertyDefaultUrl from './sounds/Default.wav'
import qwertyBeepUrl from './sounds/beep.wav'
import qwertyCorrectUrl from './sounds/correct.wav'
import cherryBlueUrl from './sounds/CherryMXBlues.mp3'
import cherryBrownUrl from './sounds/CherryMXBrowns.mp3'
import cherryBlackUrl from './sounds/CherryMXBlacks.mp3'
import topreUrl from './sounds/Topre.mp3'
import holyPandaUrl from './sounds/HolyPandas.mp3'
import gateronRedUrl from './sounds/GateronRedInks.mp3'
import bucklingSpringUrl from './sounds/BucklingSpring.mp3'
import kailhNavyUrl from './sounds/KailhBoxNavies.mp3'
import alpsBlueUrl from './sounds/SKCMBlueAlps.mp3'

export const KEY_SOUND_OPTIONS = [
  { id: 'qwerty_default', label: 'Qwerty 官网原版默认 (Default)', short: 'Qwerty 原版默认' },
  { id: 'cherry_blue', label: 'Qwerty 原版 · Cherry MX 青轴', short: 'Cherry 青轴' },
  { id: 'cherry_brown', label: 'Qwerty 原版 · Cherry MX 茶轴', short: 'Cherry 茶轴' },
  { id: 'cherry_black', label: 'Qwerty 原版 · Cherry MX 黑轴', short: 'Cherry 黑轴' },
  { id: 'topre', label: 'Qwerty 原版 · Topre 静电容', short: 'Topre 静电容' },
  { id: 'holy_panda', label: 'Qwerty 原版 · Holy Pandas 圣熊猫', short: '圣熊猫轴' },
  { id: 'gateron_red', label: 'Qwerty 原版 · Gateron 佳达隆红轴', short: '佳达隆红轴' },
  { id: 'buckling_spring', label: 'Qwerty 原版 · Buckling Spring 打字机弹簧轴', short: '打字机弹簧轴' },
  { id: 'kailh_navy', label: 'Qwerty 原版 · Kailh Box 海军轴', short: 'Box 海军轴' },
  { id: 'alps_blue', label: 'Qwerty 原版 · SKCM Alps 蓝轴', short: 'Alps 蓝轴' },
  { id: 'typewriter_synth', label: '复古机械打字机（含铜铃回车）', short: '复古打字机' },
  { id: 'mute', label: '关闭敲击音', short: '静音' },
] as const

export const ERR_SOUND_OPTIONS = [
  { id: 'qwerty_beep', label: 'Qwerty 官网原版错误音 (beep.wav)' },
  { id: 'typewriter-jam', label: '打字机卡键金属闷响' },
  { id: 'wood', label: '柔和木鱼低音' },
  { id: 'crisp', label: '清脆短促滴声' },
  { id: 'mute', label: '关闭错误音' },
] as const

const BUILTIN_DATA_URLS: Record<string, string> = {
  qwerty_default: qwertyDefaultUrl,
  qwerty_beep: qwertyBeepUrl,
  qwerty_correct: qwertyCorrectUrl,
  cherry_blue: cherryBlueUrl,
  cherry_brown: cherryBrownUrl,
  cherry_black: cherryBlackUrl,
  topre: topreUrl,
  holy_panda: holyPandaUrl,
  gateron_red: gateronRedUrl,
  buckling_spring: bucklingSpringUrl,
  kailh_navy: kailhNavyUrl,
  alps_blue: alpsBlueUrl,
}

let audioCtx: AudioContext | null = null
let noiseBuffer: AudioBuffer | null = null
let decodingStarted = false
const decodedSamples = new Map<string, AudioBuffer>()
const wordAudioCache = new Map<string, AudioBuffer>()
let activeVoiceSource: AudioBufferSourceNode | null = null

function dataUrlToArrayBuffer(dataUrl: string): ArrayBuffer {
  const comma = dataUrl.indexOf(',')
  const b64 = comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl
  const bin = atob(b64)
  const bytes = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i)
  return bytes.buffer
}

function getCtx(): AudioContext | null {
  if (!audioCtx && typeof window !== 'undefined') {
    const AC = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext
    if (AC) audioCtx = new AC()
  }
  if (audioCtx && audioCtx.state === 'suspended') {
    void audioCtx.resume()
  }
  if (audioCtx && !noiseBuffer) {
    const sr = audioCtx.sampleRate
    const len = Math.floor(sr * 0.08)
    noiseBuffer = audioCtx.createBuffer(1, len, sr)
    const ch = noiseBuffer.getChannelData(0)
    for (let i = 0; i < len; i++) {
      ch[i] = (Math.random() * 2 - 1) * Math.exp(-i / (sr * 0.015))
    }
  }
  if (audioCtx && !decodingStarted) {
    decodingStarted = true
    const ctx = audioCtx
    for (const [key, url] of Object.entries(BUILTIN_DATA_URLS)) {
      try {
        const ab = dataUrlToArrayBuffer(url)
        void ctx.decodeAudioData(ab).then(buf => {
          decodedSamples.set(key, buf)
        }).catch(() => {})
      } catch {
        // Ignore malformed sample
      }
    }
  }
  return audioCtx
}

function playDecodedOrDataUrl(sampleKey: string, volume = 0.85): void {
  const ctx = getCtx()
  const buf = decodedSamples.get(sampleKey)
  if (ctx && buf) {
    const src = ctx.createBufferSource()
    src.buffer = buf
    const gain = ctx.createGain()
    gain.gain.value = volume
    src.connect(gain)
    gain.connect(ctx.destination)
    src.start(0)
    return
  }
  const url = BUILTIN_DATA_URLS[sampleKey]
  if (url) {
    const el = new Audio(url)
    el.volume = Math.min(1, volume)
    void el.play().catch(() => {})
  }
}

export function playKeySound(profile: string): void {
  if (profile === 'mute') return
  if (profile in BUILTIN_DATA_URLS) {
    playDecodedOrDataUrl(profile, 0.88)
    return
  }
  const ctx = getCtx()
  if (!ctx || !noiseBuffer) return
  const t = ctx.currentTime
  const noise = ctx.createBufferSource()
  noise.buffer = noiseBuffer
  const filter = ctx.createBiquadFilter()
  filter.type = 'bandpass'
  filter.frequency.setValueAtTime(2200 + (Math.random() * 240 - 120), t)
  filter.Q.setValueAtTime(2.6, t)
  const nGain = ctx.createGain()
  nGain.gain.setValueAtTime(0.55, t)
  nGain.gain.exponentialRampToValueAtTime(0.001, t + 0.045)
  noise.connect(filter)
  filter.connect(nGain)
  nGain.connect(ctx.destination)
  noise.start(t)

  const metal = ctx.createOscillator()
  const mGain = ctx.createGain()
  metal.type = 'triangle'
  metal.frequency.setValueAtTime(920, t)
  metal.frequency.exponentialRampToValueAtTime(160, t + 0.032)
  mGain.gain.setValueAtTime(0.22, t)
  mGain.gain.exponentialRampToValueAtTime(0.001, t + 0.035)
  metal.connect(mGain)
  mGain.connect(ctx.destination)
  metal.start(t)
  metal.stop(t + 0.038)
}

export function playCompleteSound(keyProfile: string): void {
  if (keyProfile === 'typewriter_synth') {
    const ctx = getCtx()
    if (!ctx) return
    const t = ctx.currentTime
    ;[1760, 3520].forEach((freq, i) => {
      const bell = ctx.createOscillator()
      const gain = ctx.createGain()
      bell.type = 'sine'
      bell.frequency.setValueAtTime(freq, t)
      gain.gain.setValueAtTime(i === 0 ? 0.16 : 0.06, t)
      gain.gain.exponentialRampToValueAtTime(0.0008, t + 0.36)
      bell.connect(gain)
      gain.connect(ctx.destination)
      bell.start(t)
      bell.stop(t + 0.38)
    })
    return
  }
  playDecodedOrDataUrl('qwerty_correct', 0.72)
}

export function playErrorSound(errProfile: string): void {
  if (errProfile === 'mute') return
  if (errProfile === 'qwerty_beep') {
    playDecodedOrDataUrl('qwerty_beep', 0.82)
    return
  }
  const ctx = getCtx()
  if (!ctx) return
  const t = ctx.currentTime

  if (errProfile === 'typewriter-jam' && noiseBuffer) {
    const noise = ctx.createBufferSource()
    noise.buffer = noiseBuffer
    const filter = ctx.createBiquadFilter()
    filter.type = 'lowpass'
    filter.frequency.setValueAtTime(480, t)
    const nGain = ctx.createGain()
    nGain.gain.setValueAtTime(0.6, t)
    nGain.gain.exponentialRampToValueAtTime(0.001, t + 0.07)
    noise.connect(filter)
    filter.connect(nGain)
    nGain.connect(ctx.destination)
    noise.start(t)

    const clunk = ctx.createOscillator()
    const cGain = ctx.createGain()
    clunk.type = 'square'
    clunk.frequency.setValueAtTime(135, t)
    clunk.frequency.exponentialRampToValueAtTime(72, t + 0.09)
    cGain.gain.setValueAtTime(0.14, t)
    cGain.gain.exponentialRampToValueAtTime(0.001, t + 0.095)
    clunk.connect(cGain)
    cGain.connect(ctx.destination)
    clunk.start(t)
    clunk.stop(t + 0.1)
  } else if (errProfile === 'wood') {
    const osc = ctx.createOscillator()
    const gain = ctx.createGain()
    osc.type = 'sine'
    osc.frequency.setValueAtTime(250, t)
    osc.frequency.exponentialRampToValueAtTime(165, t + 0.09)
    gain.gain.setValueAtTime(0.28, t)
    gain.gain.exponentialRampToValueAtTime(0.001, t + 0.11)
    osc.connect(gain)
    gain.connect(ctx.destination)
    osc.start(t)
    osc.stop(t + 0.12)
  } else if (errProfile === 'crisp') {
    const osc = ctx.createOscillator()
    const gain = ctx.createGain()
    osc.type = 'sine'
    osc.frequency.setValueAtTime(460, t)
    osc.frequency.setValueAtTime(340, t + 0.04)
    gain.gain.setValueAtTime(0.16, t)
    gain.gain.exponentialRampToValueAtTime(0.001, t + 0.09)
    osc.connect(gain)
    gain.connect(ctx.destination)
    osc.start(t)
    osc.stop(t + 0.095)
  }
}

export async function playBase64Mp3(cacheKey: string, b64: string): Promise<boolean> {
  const ctx = getCtx()
  if (!ctx) return false
  try {
    if (activeVoiceSource) {
      try { activeVoiceSource.stop() } catch {}
      activeVoiceSource = null
    }
    if ('speechSynthesis' in window) window.speechSynthesis.cancel()

    let buf = wordAudioCache.get(cacheKey)
    if (!buf) {
      const ab = dataUrlToArrayBuffer(b64)
      buf = await ctx.decodeAudioData(ab)
      if (wordAudioCache.size >= 80) {
        const oldest = wordAudioCache.keys().next().value
        if (oldest) wordAudioCache.delete(oldest)
      }
      wordAudioCache.set(cacheKey, buf)
    }
    const src = ctx.createBufferSource()
    src.buffer = buf
    src.connect(ctx.destination)
    activeVoiceSource = src
    src.start(0)
    return true
  } catch {
    return false
  }
}

export function speakTts(text: string, lang: 'en-US' | 'en-GB', rate = 0.96): void {
  if (!text || typeof window === 'undefined' || !('speechSynthesis' in window)) return
  try {
    if (activeVoiceSource) {
      try { activeVoiceSource.stop() } catch {}
      activeVoiceSource = null
    }
    window.speechSynthesis.cancel()
    const utter = new SpeechSynthesisUtterance(text)
    utter.lang = lang
    utter.rate = rate
    window.speechSynthesis.speak(utter)
  } catch {
    // WebView TTS not available
  }
}
