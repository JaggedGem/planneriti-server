import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { ArrowRight, Eye, EyeOff, LoaderCircle } from "lucide-react";
import { useState } from "react";
import { useForm } from "react-hook-form";

import { Brand } from "@/components/admin/brand";
import { Button } from "@/components/ui/button";
import { isUnauthorized, requestErrorMessage } from "@/lib/api/error";

import { getSession, login } from "./api";
import { authKeys } from "./queries";
import { loginRequestSchema, type LoginRequest } from "./schemas";

export function LoginPage() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const [showPassword, setShowPassword] = useState(false);
  const { register, handleSubmit, formState: { errors } } = useForm<LoginRequest>({
    resolver: zodResolver(loginRequestSchema),
    defaultValues: { username: "", password: "" },
  });
  const signIn = useMutation({
    meta: { isLogin: true },
    mutationFn: async (credentials: LoginRequest) => {
      await login(credentials);
      const session = await getSession();
      if (!session) throw new Error("Session cookie unavailable");
      return session;
    },
    onSuccess: async (session) => {
      client.setQueryData(authKeys.session(), session);
      await navigate({ to: "/", replace: true });
    },
  });

  const error = signIn.error;
  const errorMessage = isUnauthorized(error)
    ? "The username or password is incorrect."
    : error?.message === "Session cookie unavailable"
      ? "The browser could not start a session. Open PlannerITI over HTTPS and allow cookies."
      : requestErrorMessage(error);

  return (
    <main className="standalone login-page">
      <section className="standalone-card login-card">
        <Brand />
        <div className="login-intro">
          <h1>Sign in</h1>
          <p>Manage schedule overrides for PlannerITI.</p>
        </div>
        <form className="login-form" noValidate onSubmit={handleSubmit((values) => signIn.mutate(values))}>
          <fieldset disabled={signIn.isPending}>
            <div className="form-field">
              <label htmlFor="username">Username</label>
              <input id="username" className="field-control" autoComplete="username" required
                aria-invalid={!!errors.username} aria-describedby={errors.username ? "username-error" : undefined}
                {...register("username")} />
              {errors.username && <span id="username-error" className="field-error">{errors.username.message}</span>}
            </div>
            <div className="form-field">
              <label htmlFor="password">Password</label>
              <div className="password-control">
                <input id="password" className="field-control" type={showPassword ? "text" : "password"}
                  autoComplete="current-password" required
                  aria-invalid={!!errors.password} aria-describedby={errors.password ? "password-error" : undefined}
                  {...register("password")} />
                <Button type="button" variant="ghost" size="icon" className="password-toggle"
                  aria-label={showPassword ? "Hide password" : "Show password"}
                  onClick={() => setShowPassword(!showPassword)}>
                  {showPassword ? <EyeOff aria-hidden /> : <Eye aria-hidden />}
                </Button>
              </div>
              {errors.password && <span id="password-error" className="field-error">{errors.password.message}</span>}
            </div>
            {error && <p className="field-error" role="alert">{errorMessage}</p>}
            <Button type="submit" className="login-submit">
              {signIn.isPending ? "Signing in…" : "Sign in"}
              {signIn.isPending ? <LoaderCircle className="motion-safe:animate-spin" aria-hidden /> : <ArrowRight aria-hidden />}
            </Button>
          </fieldset>
        </form>
      </section>
    </main>
  );
}
