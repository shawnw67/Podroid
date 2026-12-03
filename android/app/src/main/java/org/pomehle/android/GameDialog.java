/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
package org.pomehle.android;

import android.animation.ValueAnimator;
import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.graphics.drawable.StateListDrawable;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.animation.DecelerateInterpolator;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.function.IntConsumer;

/**
 * Shared Apple-inspired dark-glass design tokens, modals, choice pickers,
 * and tactile micro-interactions used across both the launcher and in-game UI.
 */
final class GameDialog {
    static final int BG = 0xFF0E0E11;
    static final int SHEET = 0xFF151518;
    static final int SURFACE = 0xF51A1A1E;
    static final int SURFACE_SOLID = 0xFF161619;
    static final int CARD = 0xFF222227;
    static final int CARD_ELEVATED = 0xFF2A2A31;
    static final int FIELD_BG = 0x1AFFFFFF;
    static final int BORDER = 0x22FFFFFF;
    static final int DIVIDER = 0x16FFFFFF;
    static final int TEXT = 0xFFFFFFFF;
    static final int MUTED = 0xB8FFFFFF;
    static final int SUBTLE = 0x78FFFFFF;
    static final int ACCENT = 0xFF0A84FF;
    static final int ACCENT_FOCUS = 0xFF64B5FF;
    static final int GREEN = 0xFF30D158;
    static final int GOLD = 0xFFFFD60A;
    static final int DANGER = 0xFFFF453A;
    static final int DANGER_SOFT = 0x26FF453A;
    static final int DANGER_BORDER = 0x52FF453A;
    static final int DANGER_TEXT = 0xFFFF6961;

    final Dialog dialog;
    private final Activity activity;
    private final LinearLayout body;
    private final LinearLayout actions;

    GameDialog(Activity activity, int title) {
        this(activity, activity.getText(title));
    }

    GameDialog(Activity activity, CharSequence title) {
        this.activity = activity;
        dialog = new Dialog(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        LinearLayout panel = new LinearLayout(activity);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setPadding(dp(activity, 22), dp(activity, 20), dp(activity, 22), dp(activity, 18));
        GradientDrawable panelBg = new GradientDrawable(
            GradientDrawable.Orientation.TOP_BOTTOM,
            new int[]{0xF7202026, 0xF716161A});
        panelBg.setCornerRadius(dp(activity, 26));
        panelBg.setStroke(dp(activity, 1), BORDER);
        panel.setBackground(panelBg);

        LinearLayout header = new LinearLayout(activity);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        TextView heading = text(activity, title, 19, TEXT);
        heading.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        heading.setAccessibilityHeading(true);
        header.addView(heading, new LinearLayout.LayoutParams(0, -2, 1));

        ImageView close = new ImageView(activity);
        close.setImageDrawable(new CloseDrawable(MUTED, dp(activity, 1.9f)));
        close.setScaleType(ImageView.ScaleType.FIT_CENTER);
        close.setPadding(dp(activity, 9), dp(activity, 9), dp(activity, 9), dp(activity, 9));
        close.setBackground(buttonBackground(activity, 0x1AFFFFFF, 0x18FFFFFF, 16));
        close.setContentDescription(activity.getString(R.string.close));
        close.setFocusable(true);
        close.setOnClickListener(v -> dialog.dismiss());
        addPressFeedback(close);
        LinearLayout.LayoutParams closeParams =
            new LinearLayout.LayoutParams(dp(activity, 32), dp(activity, 32));
        closeParams.setMarginStart(dp(activity, 12));
        header.addView(close, closeParams);
        panel.addView(header);

        ScrollView scroll = new ScrollView(activity);
        scroll.setClipToPadding(false);
        scroll.setVerticalScrollBarEnabled(false);
        LinearLayout.LayoutParams scrollParams = new LinearLayout.LayoutParams(-1, -2, 1);
        scrollParams.topMargin = dp(activity, 12);
        panel.addView(scroll, scrollParams);
        body = new LinearLayout(activity);
        body.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(body);

        actions = new LinearLayout(activity);
        actions.setGravity(Gravity.END);
        LinearLayout.LayoutParams footer = new LinearLayout.LayoutParams(-1, -2);
        footer.topMargin = dp(activity, 16);
        panel.addView(actions, footer);
        dialog.setContentView(panel);
        dialog.setCanceledOnTouchOutside(true);
        dialog.setOnKeyListener((d, key, event) -> {
            if (key == KeyEvent.KEYCODE_BUTTON_B) {
                if (event.getAction() == KeyEvent.ACTION_UP) {
                    d.dismiss();
                }
                return true;
            }
            if (key == KeyEvent.KEYCODE_BUTTON_A) {
                if (event.getAction() == KeyEvent.ACTION_UP) {
                    View focus = dialog.getCurrentFocus();
                    if (focus != null && focus.isClickable() && !focus.onCheckIsTextEditor()) {
                        focus.performClick();
                    }
                }
                return true;
            }
            return false;
        });
    }

    void message(CharSequence message) {
        TextView view = text(activity, message, 14, MUTED);
        view.setLineSpacing(dp(activity, 3), 1f);
        body.addView(view);
    }

    void content(View view) {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(-1, -2);
        params.topMargin = dp(activity, 12);
        body.addView(view, params);
    }

    /** Renders an iOS inset-grouped single-choice list with animated checkmarks. */
    void choices(CharSequence[] items, int selected, IntConsumer onPick) {
        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        list.setBackground(shape(activity, CARD, 18, 0x14FFFFFF));
        list.setClipToOutline(true);
        for (int i = 0; i < items.length; i++) {
            if (i > 0) {
                View divider = new View(activity);
                divider.setBackgroundColor(DIVIDER);
                LinearLayout.LayoutParams divParams = new LinearLayout.LayoutParams(-1, 1);
                divParams.setMarginStart(dp(activity, 16));
                divParams.setMarginEnd(dp(activity, 16));
                list.addView(divider, divParams);
            }
            final int index = i;
            boolean checked = i == selected;
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setMinimumHeight(dp(activity, 50));
            row.setPadding(dp(activity, 16), dp(activity, 10), dp(activity, 16), dp(activity, 10));
            row.setFocusable(true);
            row.setBackground(choiceRowBackground(activity, checked));
            row.setOnClickListener(v -> {
                dialog.dismiss();
                onPick.accept(index);
            });

            TextView label = text(activity, items[i], 15, checked ? ACCENT_FOCUS : TEXT);
            if (checked) {
                label.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
            }
            label.setMaxLines(2);
            label.setEllipsize(TextUtils.TruncateAt.END);
            row.addView(label, new LinearLayout.LayoutParams(0, -2, 1));

            if (checked) {
                ImageView check = new ImageView(activity);
                check.setImageDrawable(new CheckDrawable(ACCENT, dp(activity, 2.2f)));
                LinearLayout.LayoutParams checkParams =
                    new LinearLayout.LayoutParams(dp(activity, 18), dp(activity, 18));
                checkParams.setMarginStart(dp(activity, 12));
                row.addView(check, checkParams);
            }
            list.addView(row, new LinearLayout.LayoutParams(-1, -2));
        }
        content(list);
    }

    void action(int label, boolean primary, Runnable callback) {
        addActionButton(label, primary ? ACCENT : 0x22FFFFFF, primary ? 0x33FFFFFF : BORDER,
            TEXT, callback);
    }

    void destructiveAction(int label, Runnable callback) {
        addActionButton(label, DANGER, 0x33FFFFFF, TEXT, callback);
    }

    private void addActionButton(int label, int fill, int border, int textColor, Runnable callback) {
        TextView button = styledButton(activity, activity.getText(label), fill, border, textColor);
        addPressFeedback(button);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(0, -2, 1);
        if (actions.getChildCount() > 0) {
            params.setMarginStart(dp(activity, 10));
        }
        actions.addView(button, params);
        button.setOnClickListener(v -> {
            dialog.dismiss();
            if (callback != null) {
                callback.run();
            }
        });
    }

    void show() {
        if (actions.getChildCount() == 0) {
            actions.setVisibility(View.GONE);
        }
        dialog.show();
        Window window = dialog.getWindow();
        if (window != null) {
            window.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            window.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
            window.setDimAmount(0.60f);
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
                | WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
            int width = activity.getResources().getDisplayMetrics().widthPixels;
            window.setLayout(Math.min(dp(activity, 404), width - dp(activity, 36)), -2);
        }
    }

    static int dp(Context context, float value) {
        return Math.round(value * context.getResources().getDisplayMetrics().density);
    }

    static TextView text(Context context, CharSequence value, float size, int color) {
        TextView text = new TextView(context);
        text.setText(value);
        text.setTextColor(color);
        text.setTextSize(size);
        return text;
    }

    static GradientDrawable shape(Context context, int fill, int radius, int border) {
        return shape(context, fill, radius, border, 1);
    }

    static GradientDrawable shape(Context context, int fill, int radius, int border, float strokeDp) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setColor(fill);
        drawable.setCornerRadius(dp(context, radius));
        if (border != 0 && strokeDp > 0) {
            drawable.setStroke(Math.max(1, dp(context, strokeDp)), border);
        }
        return drawable;
    }

    static RippleDrawable buttonBackground(Context context, int fill, int border, int radius) {
        StateListDrawable states = new StateListDrawable();
        states.addState(new int[]{android.R.attr.state_focused},
            shape(context, fill, radius, ACCENT_FOCUS, 2));
        states.addState(new int[0], shape(context, fill, radius, border, 1));
        return new RippleDrawable(ColorStateList.valueOf(0x36FFFFFF), states, null);
    }

    private static Drawable choiceRowBackground(Context context, boolean selected) {
        int bg = selected ? 0x1A0A84FF : Color.TRANSPARENT;
        StateListDrawable states = new StateListDrawable();
        states.addState(new int[]{android.R.attr.state_focused},
            new ColorDrawable(0x280A84FF));
        states.addState(new int[0], new ColorDrawable(bg));
        return new RippleDrawable(ColorStateList.valueOf(0x24FFFFFF), states,
            new ColorDrawable(Color.WHITE));
    }

    static TextView button(Context context, CharSequence label, boolean primary) {
        return styledButton(context, label,
            primary ? ACCENT : 0x22FFFFFF,
            primary ? 0x33FFFFFF : BORDER,
            TEXT);
    }

    private static TextView styledButton(Context context, CharSequence label,
                                         int fill, int border, int textColor) {
        TextView button = text(context, label, 14, textColor);
        button.setGravity(Gravity.CENTER);
        button.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        button.setPadding(dp(context, 14), dp(context, 11), dp(context, 14), dp(context, 11));
        button.setMinHeight(dp(context, 46));
        button.setFocusable(true);
        button.setBackground(buttonBackground(context, fill, border, 15));
        return button;
    }

    /** Subtle iOS-like tactile press scaling without consuming clicks. */
    static void addPressFeedback(View view) {
        view.setOnTouchListener((v, event) -> {
            int action = event.getActionMasked();
            if (action == MotionEvent.ACTION_DOWN) {
                v.animate().scaleX(0.965f).scaleY(0.965f).setDuration(80)
                    .setInterpolator(new DecelerateInterpolator()).start();
            } else if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                v.animate().scaleX(1f).scaleY(1f).setDuration(140)
                    .setInterpolator(new DecelerateInterpolator()).start();
            }
            return false;
        });
    }

    /** Crisp vector checkmark for single-choice rows. */
    private static final class CheckDrawable extends Drawable {
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();

        CheckDrawable(int color, float strokeWidth) {
            paint.setColor(color);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(strokeWidth);
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setStrokeJoin(Paint.Join.ROUND);
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            float s = Math.min(b.width(), b.height());
            if (s <= 0) {
                return;
            }
            float cx = b.exactCenterX();
            float cy = b.exactCenterY();
            float u = s / 24f;
            path.reset();
            path.moveTo(cx - 7.5f * u, cy + 0.5f * u);
            path.lineTo(cx - 2.2f * u, cy + 5.8f * u);
            path.lineTo(cx + 8.0f * u, cy - 5.2f * u);
            canvas.drawPath(path, paint);
        }

        @Override public void setAlpha(int alpha) { paint.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter cf) { paint.setColorFilter(cf); }
        @Override @SuppressWarnings("deprecation") public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** Crisp vector close (×) icon for dialog headers. */
    private static final class CloseDrawable extends Drawable {
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

        CloseDrawable(int color, float strokeWidth) {
            paint.setColor(color);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(strokeWidth);
            paint.setStrokeCap(Paint.Cap.ROUND);
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            float s = Math.min(b.width(), b.height());
            if (s <= 0) {
                return;
            }
            float cx = b.exactCenterX();
            float cy = b.exactCenterY();
            float r = s * 0.27f;
            canvas.drawLine(cx - r, cy - r, cx + r, cy + r, paint);
            canvas.drawLine(cx + r, cy - r, cx - r, cy + r, paint);
        }

        @Override public void setAlpha(int alpha) { paint.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter cf) { paint.setColorFilter(cf); }
        @Override @SuppressWarnings("deprecation") public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /**
     * Smooth iOS-style toggle switch (Apple Green #30D158 when ON, dark graphite
     * capsule when OFF, floating pure-white thumb with subtle shadow).
     */
    static final class IosSwitch extends View {
        private final Paint trackPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint thumbPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF trackRect = new RectF();
        private boolean checked;
        private float progress;
        private ValueAnimator animator;
        private java.util.function.Consumer<Boolean> listener;

        IosSwitch(Context context, boolean initial) {
            super(context);
            checked = initial;
            progress = initial ? 1f : 0f;
            thumbPaint.setColor(Color.WHITE);
            thumbPaint.setShadowLayer(dp(context, 2.5f), 0, dp(context, 1), 0x48000000);
            setLayerType(LAYER_TYPE_SOFTWARE, null);
        }

        boolean isChecked() {
            return checked;
        }

        void setOnCheckedChangeListener(java.util.function.Consumer<Boolean> listener) {
            this.listener = listener;
        }

        void toggle() {
            setChecked(!checked, true);
        }

        void setChecked(boolean value, boolean notify) {
            if (checked == value) {
                return;
            }
            checked = value;
            if (animator != null) {
                animator.cancel();
            }
            animator = ValueAnimator.ofFloat(progress, checked ? 1f : 0f);
            animator.setDuration(180);
            animator.setInterpolator(new DecelerateInterpolator());
            animator.addUpdateListener(a -> {
                progress = (float) a.getAnimatedValue();
                invalidate();
            });
            animator.start();
            if (notify && listener != null) {
                listener.accept(checked);
            }
        }

        @Override
        protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
            setMeasuredDimension(dp(getContext(), 50), dp(getContext(), 30));
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float w = getWidth();
            float h = getHeight();
            float inset = dp(getContext(), 2);
            trackRect.set(inset, inset, w - inset, h - inset);
            float radius = trackRect.height() / 2f;
            trackPaint.setColor(blendColor(0xFF39393F, GREEN, progress));
            canvas.drawRoundRect(trackRect, radius, radius, trackPaint);

            float thumbInset = dp(getContext(), 2.2f);
            float thumbRadius = radius - thumbInset;
            float minCx = trackRect.left + thumbInset + thumbRadius;
            float maxCx = trackRect.right - thumbInset - thumbRadius;
            float cx = minCx + (maxCx - minCx) * progress;
            canvas.drawCircle(cx, trackRect.centerY(), thumbRadius, thumbPaint);
        }

        private static int blendColor(int from, int to, float t) {
            int r = Math.round(Color.red(from) + (Color.red(to) - Color.red(from)) * t);
            int g = Math.round(Color.green(from) + (Color.green(to) - Color.green(from)) * t);
            int b = Math.round(Color.blue(from) + (Color.blue(to) - Color.blue(from)) * t);
            return Color.rgb(r, g, b);
        }
    }
}
