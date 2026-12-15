// interface

#include <Arduino.h>

#define PIN_ENABLE 4
#define PIN_PWM 11
#define PIN_TACH 2

typedef unsigned long micros_t;
typedef unsigned char speed_t;

void setSpeed(byte speed);
void onTach();

// var

volatile micros_t last = 0;
volatile micros_t avgDelta = 0;
volatile bool running = true;

// implementation

void setup() {
  // put your setup code here, to run once:
  pinMode(LED_BUILTIN, OUTPUT);
  pinMode(PIN_ENABLE, OUTPUT);
  pinMode(PIN_PWM, OUTPUT);
  pinMode(PIN_TACH, INPUT_PULLUP);
  Serial.begin(115200);

  setSpeed(255);

  attachInterrupt(digitalPinToInterrupt(PIN_TACH), onTach, FALLING);
}

void loop() {
  // 1/delta ( divide by two because there are two pulses per revolution) * 60 * 1000 * 1000 (to get it from 1/microsecond to 1/minute)
  if (micros() - last > avgDelta * 3) {
    Serial.println(0);
    if (running) {
      // Reset the boost converter to try and restart a stalling fan
      digitalWrite(PIN_ENABLE, HIGH);
      delay(10);
      digitalWrite(PIN_ENABLE, LOW);
    }
  } else {
    unsigned long rpm = 60L * 1000 * 1000 / avgDelta / 2;
    Serial.println(rpm);
  }

  static speed_t newSpeed = 0;
  while (Serial.available() > 0) {
    speed_t next = Serial.read();

    if (next == '\n') {
      setSpeed(newSpeed);
      newSpeed = 0;
      continue;
    } else if (next > '9' || next < '0') {
      continue;
    }

    newSpeed *= 10;
    newSpeed += next - '0';
  }

  delay(100);
}

void setSpeed(speed_t speed) {
  if (!running) {
    last = micros();
    avgDelta = 0;
  }

  analogWrite(PIN_PWM, speed);
  digitalWrite(PIN_ENABLE, speed == 0); // LOW activates the boost converter
  running = speed != 0;
}

void onTach() {
  micros_t now = micros();
  micros_t delta = now - last;
  last = now;

  if (avgDelta == 0) {
    avgDelta = delta;
  } else {
    avgDelta = (avgDelta * 15 + delta) / 16;
  }
}
