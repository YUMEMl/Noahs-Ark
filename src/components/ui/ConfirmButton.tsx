import {
  useEffect,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
} from "react";
import { confirmClickAction } from "../../lib/confirm";
import { useOverlay } from "../../lib/overlayStack";

interface ConfirmButtonProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onClick" | "children"> {
  /** 2 回目のクリックで実行する処理 */
  onConfirm: () => void;
  children: ReactNode;
  /** 1 回目のクリック後に表示する内容（例:「削除する」） */
  confirmLabel: ReactNode;
  /** 確認待ちのときの aria-label / title */
  confirmTitle: string;
  /** 確認待ちのときに className の代わりに使うクラス（省略時は className のまま） */
  armedClassName?: string;
  armedStyle?: CSSProperties;
  /** クリックがリスト行などの親に伝わらないようにする */
  stopPropagation?: boolean;
  timeoutMs?: number;
}

/**
 * 取り消せない操作用の 2 段階ボタン。1 回目で確認表示に変わり、もう一度押すと実行する。
 * 一定時間たつか、フォーカスが外れるか、Esc で元に戻る。
 * WebView2 では window.confirm() がブラウザのダイアログになるため、その代わりに使う。
 */
export function ConfirmButton({
  onConfirm,
  children,
  confirmLabel,
  confirmTitle,
  armedClassName,
  armedStyle,
  stopPropagation = false,
  timeoutMs = 3000,
  className,
  style,
  title,
  onBlur,
  onKeyDown,
  ...rest
}: ConfirmButtonProps) {
  const [armed, setArmed] = useState(false);
  const timerRef = useRef<number | null>(null);
  const armedAtRef = useRef<number | null>(null);
  const buttonRef = useRef<HTMLButtonElement | null>(null);

  const clearTimer = () => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  };

  useEffect(() => clearTimer, []);
  // While armed, Esc disarms only this button and leaves the menu around it open.
  useOverlay(armed, () => disarm(), { refs: [buttonRef] });

  const disarm = () => {
    clearTimer();
    armedAtRef.current = null;
    setArmed(false);
  };

  const handleClick = (e: MouseEvent<HTMLButtonElement>) => {
    if (stopPropagation) e.stopPropagation();
    const action = confirmClickAction(armed ? armedAtRef.current : null, performance.now());
    if (action === "arm") {
      armedAtRef.current = performance.now();
      setArmed(true);
      clearTimer();
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        armedAtRef.current = null;
        setArmed(false);
      }, timeoutMs);
      return;
    }
    // ダブルクリックの 2 回目は実行にしない
    if (action === "ignore") return;
    disarm();
    onConfirm();
  };

  return (
    <button
      ref={buttonRef}
      type="button"
      {...rest}
      onClick={handleClick}
      onBlur={(e) => {
        disarm();
        onBlur?.(e);
      }}
      onKeyDown={onKeyDown}
      className={armed && armedClassName !== undefined ? armedClassName : className}
      style={armed ? { ...style, ...armedStyle } : style}
      title={armed ? confirmTitle : title}
      aria-label={armed ? confirmTitle : rest["aria-label"]}
    >
      {armed ? confirmLabel : children}
    </button>
  );
}
