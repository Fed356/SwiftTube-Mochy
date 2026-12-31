package com.mochy.flotante;

import android.accessibilityservice.AccessibilityService;
import android.app.*;
import android.content.*;
import android.graphics.*;
import android.media.AudioManager;
import android.os.*;
import android.provider.Settings;
import android.view.*;
import android.view.accessibility.AccessibilityEvent;

public class MochyActivity extends NativeActivity {
    static boolean viva, adelante;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        viva = true;
        if (Build.VERSION.SDK_INT >= 33)
            requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, 1);
        String activos = Settings.Secure.getString(getContentResolver(), Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES);
        if (activos == null || !activos.contains(getPackageName() + "/"))
            startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS));
    }
    @Override protected void onResume() {
        super.onResume();
        adelante = true;
    }
    @Override protected void onPause() {
        adelante = false;
        super.onPause();
    }
    @Override protected void onDestroy() {
        viva = false;
        super.onDestroy();
    }

    // la llama la parte en Rust cada vez que cambia el tema
    public void cancion(String titulo, String artista) {
        NotificationManager n = getSystemService(NotificationManager.class);
        n.createNotificationChannel(new NotificationChannel("cancion", "Canción actual", NotificationManager.IMPORTANCE_LOW));
        n.notify(2, new Notification.Builder(this, "cancion")
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(titulo)
            .setContentText(artista)
            .setOnlyAlertOnce(true)
            .build());
    }

    public static class Teclas extends AccessibilityService {
        final Handler reloj = new Handler(Looper.getMainLooper());
        final Runnable ocultar = this::quitar;
        AudioManager audio;
        Panel panel;
        boolean tomada;

        @Override protected void onServiceConnected() {
            audio = (AudioManager) getSystemService(AUDIO_SERVICE);
        }
        @Override public void onAccessibilityEvent(AccessibilityEvent e) {}
        @Override public void onInterrupt() {}
        @Override public void onDestroy() { quitar(); super.onDestroy(); }

        // en segundo plano: abierta en recientes, pero no en pantalla
        boolean enSegundoPlano() {
            return viva && !adelante && !getSystemService(ActivityManager.class).getAppTasks().isEmpty();
        }

        @Override protected boolean onKeyEvent(KeyEvent e) {
            int tecla = e.getKeyCode();
            if (tecla != KeyEvent.KEYCODE_VOLUME_UP && tecla != KeyEvent.KEYCODE_VOLUME_DOWN) return false;
            if (e.getAction() == KeyEvent.ACTION_DOWN) {
                // en una llamada los botones siguen siendo del sistema
                tomada = enSegundoPlano() && audio.getMode() == AudioManager.MODE_NORMAL;
                if (tomada) {
                    audio.adjustStreamVolume(3, tecla == KeyEvent.KEYCODE_VOLUME_UP ? 1 : -1, 0);
                    mostrar();
                } else quitar();
            }
            return tomada;
        }

        void mostrar() {
            if (panel == null) {
                float d = getResources().getDisplayMetrics().density;
                WindowManager.LayoutParams p = new WindowManager.LayoutParams((int) (320 * d), (int) (96 * d),
                    WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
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
