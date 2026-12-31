/** What a learner's record comes to. It is the learner's browser that says so. */
export interface CourseResult {
  completed: boolean;
  /** `null` when the course has nothing to pass, or not yet. */
  passed: boolean | null;
  /** 0 to 100, or `null` when nothing was scored. */
  score: number | null;
  /** Time spent in the course, all visits of this attempt together. */
  seconds: number;
  /** 1 the first time, one more for each `retake`. */
  attempt: number;
  retake: boolean;
  /** Every question answered right at once, in the first attempt. `null` when the course doesn't tell: only SCORMCraft's do. */
  firstTry: boolean | null;
  /** The best of all attempts, this one too: a retake doesn't take away that a learner had passed. */
  best: { attempt: number; completed: boolean; passed: boolean | null; score: number | null };
}

/** The learner's place and answers. Keep it as it is, as JSON. */
export type SavedCourse = { format: 1; [key: string]: unknown };

export interface CourseOptions {
  /** The address of `scormcraft-frame.html`, on the site that has the courses. */
  frame: string;
  /**
   * Allow a `frame` on the app's own address. A course there can do all that the app can,
   * so only for courses you trust as much as your own code. Default false: `openCourse` throws.
   */
  sameOrigin?: boolean;
  /** The folder of the unzipped course, or a page in it, counted from the frame's page: `fire-safety/`. */
  course: string;
  /** Default `modal`. */
  show?: 'modal' | 'inline' | 'fullscreen';
  /** Where to show it, for `inline`. It fills this element, so give that a height. */
  into?: Element;
  /** The dialog's size in pixels, for `modal`: a phone's shape for skill cards. Never larger than the window. */
  size?: { width?: number; height?: number };
  /** The name shown above the course and read by a screen reader. */
  title?: string;
  /** Who a SCORM package is told is learning. Leave out what it needn't know. */
  learner?: { id?: string; name?: string };
  /** What `save` was last given for this learner and course, or nothing on a first visit. If this fails the course doesn't start. */
  load?: () => Promise<SavedCourse | null | undefined> | SavedCourse | null | undefined;
  /** Keep the learner's place. Called often; one that fails is tried again. */
  save?: (saved: SavedCourse, result: CourseResult) => Promise<unknown> | unknown;
  /** Start over, as the next attempt. */
  retake?: boolean;
  /** Close a modal or full-screen course when the learner leaves it from inside. Default true. */
  closeOnExit?: boolean;
  /** The words around the course. */
  labels?: Partial<Record<'close' | 'loading' | 'previous' | 'next' | 'part', string>>;
  /** The result changed. */
  onProgress?: (result: CourseResult) => void;
  /** The course is completed for the first time in this attempt. */
  onComplete?: (result: CourseResult) => void;
  /** The course is closed and saved. `null` if it never started. */
  onClose?: (result: CourseResult | null) => void;
  onError?: (error: Error) => void;
}

export interface OpenedCourse {
  /** How the learner stands, or `null` before the course has started. */
  readonly result: CourseResult | null;
  /** Settles with the result once the course is closed and saved. */
  readonly closed: Promise<CourseResult | null>;
  close(): Promise<CourseResult | null>;
}

export function openCourse(options: CourseOptions): OpenedCourse;
/** The result in what `save` was given, to show it without opening the course. */
export function resultOf(saved: SavedCourse | null | undefined): CourseResult;
