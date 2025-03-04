import os
from sendgrid import SendGridAPIClient
from sendgrid.helpers.mail import Mail
from dotenv import load_dotenv
from fastapi.templating import Jinja2Templates

load_dotenv()

# Initialize templates
templates = Jinja2Templates(directory="templates")

def send_email(to_email: str, subject: str, html_content: str):
    """Send an email using SendGrid."""
    try:
        message = Mail(
            from_email=os.environ.get('FROM_EMAIL'),
            to_emails=to_email,
            subject=subject,
            html_content=html_content
        )
        
        sg = SendGridAPIClient(os.environ.get('SENDGRID_API_KEY'))
        response = sg.send(message)
        return {
            "status_code": response.status_code,
            "success": 200 <= response.status_code < 300
        }
    except Exception as e:
        return {
            "status_code": 500,
            "success": False,
            "error": str(e)
        }

def send_verification_email(to_email: str, verification_url: str):
    """Send a verification email to a new user."""
    subject = "Verify your PlannerITI account"
    html_content = f"""
    <h2>Welcome to PlannerITI!</h2>
    <p>Please click the link below to verify your email address:</p>
    <p><a href="{verification_url}">Verify Email Address</a></p>
    <p>If you didn't create a PlannerITI account, you can safely ignore this email.</p>
    """
    return send_email(to_email, subject, html_content)

def send_password_reset_email(to_email: str, reset_url: str):
    """Send a password reset email using the HTML template."""
    try:
        # Render the HTML template
        html_content = templates.get_template("reset_password_email.html").render(
            reset_url=reset_url
        )
        
        subject = "Reset Your PlannerITI Password"
        return send_email(to_email, subject, html_content)
        
    except Exception as e:
        return {
            "status_code": 500,
            "success": False,
            "error": str(e)
        }

def send_delete_confirmation_email(to_email: str, delete_url: str):
    """Send a account deletion confirmation email using the HTML template."""
    try:
        # Render the HTML template
        html_content = templates.get_template("account_deletion_email.html").render(
            delete_url=delete_url
        )
        
        subject = "Confirm Your PlannerITI Account Deletion"
        return send_email(to_email, subject, html_content)
        
    except Exception as e:
        return {
            "status_code": 500,
            "success": False,
            "error": str(e)
        }