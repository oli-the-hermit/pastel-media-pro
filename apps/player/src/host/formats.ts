/**
 * What this browser says it can play, for the format test page (`#formats`): each format is asked about in the three
 * ways a browser can be asked. An answer is what the browser claims, not a file that was tried.
 */

export type FormatId =
  | 'mp4H264' | 'mp4Hevc' | 'mp4Hevc10' | 'mp4Av1' | 'webmVp9' | 'webmAv1' | 'mkvH264' | 'mkvHevc' | 'hls'
  | 'aac' | 'mp3' | 'opus' | 'flac' | 'ac3' | 'eac3' | 'dts';

export interface Format {
  id: FormatId;
  kind: 'video' | 'audio';
  /** The content type that is asked about. */
  type: string;
}

const video = (id: FormatId, type: string): Format => ({ id, kind: 'video', type });
const audio = (id: FormatId, type: string): Format => ({ id, kind: 'audio', type });

// High profile H.264 and Main / Main 10 HEVC and Main AV1, each at the level of a 1080p film.
export const FORMATS: readonly Format[] = [
  video('mp4H264', 'video/mp4; codecs="avc1.640028"'),
  video('mp4Hevc', 'video/mp4; codecs="hvc1.1.6.L120.90"'),
  video('mp4Hevc10', 'video/mp4; codecs="hvc1.2.4.L120.90"'),
  video('mp4Av1', 'video/mp4; codecs="av01.0.08M.08"'),
  video('webmVp9', 'video/webm; codecs="vp09.00.40.08"'),
  video('webmAv1', 'video/webm; codecs="av01.0.08M.08"'),
  video('mkvH264', 'video/x-matroska; codecs="avc1.640028"'),
  video('mkvHevc', 'video/x-matroska; codecs="hvc1.1.6.L120.90"'),
  video('hls', 'application/vnd.apple.mpegurl'),
  audio('aac', 'audio/mp4; codecs="mp4a.40.2"'),
  audio('mp3', 'audio/mpeg'),
  audio('opus', 'audio/ogg; codecs="opus"'),
  audio('flac', 'audio/flac'),
  audio('ac3', 'audio/mp4; codecs="ac-3"'),
  audio('eac3', 'audio/mp4; codecs="ec-3"'),
  audio('dts', 'audio/mp4; codecs="dtsc"'),
];

/** `unavailable`: this browser has no such way of asking. */
export interface Answer {
  /** `canPlayType`. */
  element: 'probably' | 'maybe' | 'no';
  /** `MediaSource.isTypeSupported`. */
  source: 'yes' | 'no' | 'unavailable';
  /** `navigator.mediaCapabilities.decodingInfo`; `smooth` and `efficient` (usually: by the hardware) only when it can. */
  decoding: { can: 'yes'; smooth: boolean; efficient: boolean } | { can: 'no' | 'unavailable' };
}

async function decoding({ kind, type }: Format): Promise<Answer['decoding']> {
  const capabilities = navigator.mediaCapabilities;
  if (!capabilities?.decodingInfo) return { can: 'unavailable' };
  try {
    const found = await capabilities.decodingInfo({
      type: 'file',
      // The size of a 1080p film, which the question needs.
      ...(kind === 'video' ? { video: { contentType: type, width: 1920, height: 1080, bitrate: 8_000_000, framerate: 30 } } : { audio: { contentType: type } }),
    });
    return found.supported ? { can: 'yes', smooth: found.smooth, efficient: found.powerEfficient } : { can: 'no' };
  } catch {
    // A type it will not even consider.
    return { can: 'no' };
  }
}

export async function askFormat(format: Format): Promise<Answer> {
  const element = document.createElement(format.kind).canPlayType(format.type);
  const source = typeof MediaSource === 'undefined' ? 'unavailable' : MediaSource.isTypeSupported(format.type) ? 'yes' : 'no';
  return { element: element === 'probably' || element === 'maybe' ? element : 'no', source, decoding: await decoding(format) };
}
