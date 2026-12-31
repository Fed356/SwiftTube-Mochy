package com.mochy.flotante;

import android.app.*;
import android.content.*;
import android.graphics.*;
import android.media.AudioManager;
import android.net.Uri;
import android.os.*;
import android.provider.Settings;
import android.view.*;

public class MochyActivity extends NativeActivity {
    static boolean adelante;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        if (!Settings.canDrawOverlays(this))
            startActivity(new Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:" + getPackageName())));
    }
    @Override protected void onResume() {
        super.onResume();
        adelante = true;
        startForegroundService(new Intent(this, Servicio.class));
    }
    @Override protected void onPause() {
        adelante = false;
        super.onPause();
    }

    public static class Servicio extends Service {
        final Handler reloj = new Handler(Looper.getMainLooper());
        final Runnable ocultar = this::quitar;
        AudioManager audio;
        Panel panel;
        final BroadcastReceiver cambio = new BroadcastReceiver() {
            @Override public void onReceive(Context c, Intent i) {
                // 3 = música. Con la app adelante se usa el panel de adentro
                if (i.getIntExtra("android.media.EXTRA_VOLUME_STREAM_TYPE", -1) == 3 && !adelante) mostrar();
            }
        };

        @Override public IBinder onBind(Intent i) { return null; }

        @Override public void onCreate() {
            audio = (AudioManager) getSystemService(AUDIO_SERVICE);
            getSystemService(NotificationManager.class).createNotificationChannel(
                new NotificationChannel("volumen", "Panel de volumen", NotificationManager.IMPORTANCE_MIN));
            startForeground(1, new Notification.Builder(this, "volumen")
                .setSmallIcon(android.R.drawable.ic_lock_silent_mode_off)
                .setContentTitle("Panel de volumen activo").build());
            IntentFilter f = new IntentFilter("android.media.VOLUME_CHANGED_ACTION");
            if (Build.VERSION.SDK_INT >= 33) registerReceiver(cambio, f, Context.RECEIVER_EXPORTED);
            else registerReceiver(cambio, f);
        }

        @Override public void onDestroy() { unregisterReceiver(cambio); quitar(); }

        void mostrar() {
            if (!Settings.canDrawOverlays(this)) return;
            if (panel == null) {
                float d = getResources().getDisplayMetrics().density;
                WindowManager.LayoutParams p = new WindowManager.LayoutParams((int) (320 * d), (int) (96 * d),
                    WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE, PixelFormat.TRANSLUCENT);
                p.gravity = Gravity.TOP | Gravity.CENTER_HORIZONTAL;
                p.y = (int) (40 * d);
                panel = new Panel(this);
                getSystemService(WindowManager.class).addView(panel, p);
            }
            panel.invalidate();
            esperar();
        }
        void esperar() {
            reloj.removeCallbacks(ocultar);
            reloj.postDelayed(ocultar, 3000);
        }
        void quitar() {
            if (panel != null) getSystemService(WindowManager.class).removeView(panel);
            panel = null;
        }

        class Panel extends View {
            final Paint pincel = new Paint(Paint.ANTI_ALIAS_FLAG);
            Panel(Context c) { super(c); }

            @Override protected void onDraw(Canvas c) {
                float w = getWidth(), h = getHeight(), u = w / 320f;
                int max = audio.getStreamMaxVolume(3);
                float nivel = audio.getStreamVolume(3) / (float) max;
                pincel.setColor(0xF017172B);
                c.drawRoundRect(0, 0, w, h, 20 * u, 20 * u, pincel);
                pincel.setColor(Color.WHITE);
                pincel.setTextSize(18 * u);
                c.drawText("Mochy", 20 * u, 32 * u, pincel);
                c.drawText(String.valueOf(Math.round(nivel * 100)), 270 * u, 72 * u, pincel);
                RectF barra = new RectF(20 * u, 50 * u, 255 * u, 80 * u);
                pincel.setColor(0xFF34344A);
                c.drawRoundRect(barra, 15 * u, 15 * u, pincel);
                // la ola
                float fin = barra.left + barra.width() * nivel;
                Path ola = new Path();
                double t = SystemClock.uptimeMillis() / 200.0;
                ola.moveTo(barra.left, barra.bottom);
                for (float x = barra.left; x <= fin; x += 3)
                    ola.lineTo(x, barra.top + (10 + 4 * (float) Math.sin(x / (7 * u) - t)) * u);
                ola.lineTo(fin, barra.bottom);
                Path forma = new Path();
                forma.addRoundRect(barra, 15 * u, 15 * u, Path.Direction.CW);
                c.save();
                c.clipPath(forma);
                pincel.setColor(0xFF1EA7FF);
                c.drawPath(ola, pincel);
                c.restore();
                postInvalidateDelayed(33);
            }

            @Override public boolean onTouchEvent(MotionEvent e) {
                float u = getWidth() / 320f;
                float n = Math.max(0, Math.min(1, (e.getX() - 20 * u) / (235 * u)));
                audio.setStreamVolume(3, Math.round(n * audio.getStreamMaxVolume(3)), 0);
                invalidate();
                esperar();
                return true;
            }
        }
    }
}
