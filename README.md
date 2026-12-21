# NVIDIA GPU Fan Controller

Drives a PWM fan based on the temperature of an NVIDIA GPU.

The project consists of two parts:
- Driver (the rust project at the repo root): Communicates with the controller and the GPU to drive the fan curve
- Controller firmware (in the `firmware/` directory): Reads the fan tachometer and writes the PWM signal. Communicates with the driver over a serial connection

The fan curve is determined automatically based on an adjustable target and maximum temperature. The maximum temperature is lowered automatically when the GPU begins to throttle
